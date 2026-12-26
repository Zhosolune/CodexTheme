// 常驻模式的安装、状态和还原。
use crate::{
    Result,
    links::{self, Locations, SERVICE},
    storage, windows,
};
use serde_json::{Value, json};
use std::{
    fs,
    net::{Ipv4Addr, TcpListener},
    path::Path,
    process::Command,
    thread,
    time::Duration,
};

/// 检查当前目录的主题服务是否持有独占锁。
pub fn service_running(dir: &Path) -> bool {
    fs::File::options()
        .write(true)
        .open(dir.join("service.lock"))
        .is_ok_and(|file| file.try_lock().is_err())
}

/// 状态查询不创建启动项，也不启动或连接客户端。
pub fn status(folder: &Path) -> Value {
    let dir = folder.join("resident");
    let installed = dir.join("enabled").is_file();
    let running = service_running(&dir);
    let label = if running {
        fs::read_to_string(dir.join("status")).unwrap_or("常驻服务启动中".into())
    } else if installed {
        "服务已停止，请点击修复".into()
    } else {
        "登录后自动应用主题".into()
    };
    json!({"enabled":installed,"running":running,"label":label,"recovery":dir.join("port").is_file()})
}

// 仅移除自己的自启入口。服务检测到标记消失，先清理样式，再主动退出。
fn uninstall(dir: &Path, places: &Locations, service: &Path, port: u16) -> Result<()> {
    let enabled = dir.join("enabled");
    if enabled.exists() {
        fs::remove_file(enabled).map_err(|_| "无法关闭常驻服务。")?
    }
    for _ in 0..140 {
        if !service_running(dir) {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    if service_running(dir) {
        return Err("服务正在清理样式，请稍后重试。".into());
    }
    let startup = links::startup(dir, places, service, false);
    links::restore(dir, places, port)?;
    startup?;
    fs::remove_file(dir.join("port")).map_err(|_| "保留了还原记录，请重试。")?;
    Ok(())
}

/// 当前用户安装和还原共用互斥锁。每个入口先备份，首次启用中途失败时原地还原。
pub fn configure(folder: &Path, enable: bool) -> Result<Value> {
    let _com = links::Apartment::start()?;
    let places = Locations::current()?;
    let service = folder.parent().ok_or("找不到安装目录")?.join(SERVICE);
    let dir = folder.join("resident");
    fs::create_dir_all(&dir).map_err(|_| "无法写入服务目录。")?;
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("install.lock"))
        .map_err(|_| "无法打开安装锁。")?;
    lock.try_lock().map_err(|_| "另一项服务配置正在进行。")?;
    let record = dir.join("port");
    let fresh = !record.exists();
    let port = if fresh {
        if !enable {
            return Ok(status(folder));
        }
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| "无法分配本机端口")?;
        listener
            .local_addr()
            .map_err(|_| "无法读取本机端口")?
            .port()
    } else {
        fs::read_to_string(&record)
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|v| *v != 0)
            .ok_or("服务配置损坏，已保留备份。")?
    };
    if !enable {
        uninstall(&dir, &places, &service, port)?;
        return Ok(status(folder));
    }
    if fresh
        && places
            .startup
            .try_exists()
            .map_err(|_| "无法检查现有登录启动项。")?
    {
        return Err("已有同名登录启动项，请先核对所属程序。".into());
    }
    if !service.is_file() {
        return Err("缺少 CodexThemeService.exe，请重新安装 Codex Theme。".into());
    }
    let app = windows::locate()?;
    let bytes = port.to_string();
    storage::atomic_write(&record, bytes.as_bytes()).map_err(|_| "无法保存还原记录。")?;
    let result = (|| -> Result<()> {
        links::configure(&dir, &places, &app.exe, port, !fresh)?;
        links::startup(&dir, &places, &service, true)?;
        storage::atomic_write(&dir.join("enabled"), bytes.as_bytes())
            .map_err(|_| "无法开启常驻服务。")?;
        if !service_running(&dir) {
            let mut child = Command::new(&service)
                .current_dir(folder.parent().ok_or("无法定位安装目录")?)
                .spawn()
                .map_err(|_| "常驻程序无法启动。")?;
            for _ in 0..60 {
                if service_running(&dir) {
                    return Ok(());
                }
                if child.try_wait().is_ok_and(|v| v.is_some()) {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            return Err("常驻服务启动超时。".into());
        }
        Ok(())
    })();
    if let Err(err) = result {
        if fresh && let Err(restore) = uninstall(&dir, &places, &service, port) {
            return Err(format!("{err}还原未完成。{restore}"));
        }
        return Err(err);
    }
    Ok(status(folder))
}
