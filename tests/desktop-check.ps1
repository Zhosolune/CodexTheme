# 用独立的 Windows 作业对象跟踪本次 Node 测试及其子进程，不读取窗口标题或用户输入。
# 在仓库根目录用 pwsh -NoProfile -File tests/desktop-check.ps1 [--suite width] 运行。
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;

public static class DesktopCheck {
    delegate void Hook(IntPtr hook, uint evt, IntPtr hwnd, int obj, int child, uint thread, uint time);
    delegate bool Visit(IntPtr hwnd, IntPtr data);
    [StructLayout(LayoutKind.Sequential)]
    struct Accounting {
        public long user, kernel, periodUser, periodKernel;
        public uint faults, total, active, terminated;
    }
    [DllImport("kernel32", SetLastError=true)] static extern IntPtr CreateJobObject(IntPtr attr, string name);
    [DllImport("kernel32", SetLastError=true)] static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
    [DllImport("kernel32", SetLastError=true)] static extern bool QueryInformationJobObject(IntPtr job, int type, out Accounting info, int len, IntPtr used);
    [DllImport("kernel32")] static extern bool IsProcessInJob(IntPtr process, IntPtr job, out bool member);
    [DllImport("kernel32")] static extern IntPtr OpenProcess(int access, bool inherit, uint pid);
    [DllImport("kernel32")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("user32", SetLastError=true)] static extern IntPtr SetWinEventHook(uint from, uint to, IntPtr module, Hook callback, uint pid, uint thread, uint flags);
    [DllImport("user32")] static extern bool UnhookWinEvent(IntPtr hook);
    [DllImport("user32")] static extern bool EnumWindows(Visit visit, IntPtr data);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr hwnd);
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int left,top,right,bottom; }
    [DllImport("user32")] static extern bool GetWindowRect(IntPtr hwnd,out Rect rect);
    [DllImport("user32")] static extern uint GetWindowLongW(IntPtr hwnd,int index);
    [DllImport("user32")] static extern IntPtr GetAncestor(IntPtr hwnd, uint type);
    [DllImport("user32")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, System.Text.StringBuilder buffer, int count);
    [DllImport("user32")] static extern bool PeekMessage(IntPtr msg, IntPtr hwnd, uint from, uint to, uint flags);
    [DllImport("user32")] static extern IntPtr DispatchMessage(IntPtr msg);

    // 事件钩子捕捉短暂显示，定时枚举补查仍在显示的顶层窗口。
    public static int Run(ProcessStartInfo start, bool headed) {
        var job = CreateJobObject(IntPtr.Zero, null);
        if (job == IntPtr.Zero) throw new Win32Exception();
        var shown = new HashSet<IntPtr>();
        var focused = new HashSet<IntPtr>();
        var empty = new HashSet<IntPtr>();
        var targets = new HashSet<IntPtr>();
        void Check(IntPtr hwnd, bool foreground) {
            if (hwnd == IntPtr.Zero || GetAncestor(hwnd, 2) != hwnd) return;
            GetWindowThreadProcessId(hwnd, out uint pid);
            var process = OpenProcess(0x1000, false, pid);
            if (process == IntPtr.Zero) return;
            try {
                if (!IsProcessInJob(process, job, out bool ours) || !ours) return;
                // 零面积句柄若后续有面积，仍会按显示计数。
                if (!foreground && GetWindowRect(hwnd,out Rect r) && (r.right==r.left || r.bottom==r.top)) {
                    empty.Add(hwnd);
                    return;
                }
                var name = new System.Text.StringBuilder(128);
                GetClassName(hwnd,name,name.Capacity);
                // Tao 为接收 WM_PAINT 创建透明分层工具窗，单独报告。任何抢焦点事件仍计为失败。
                const uint flags = 0x080800a0; // NOACTIVATE | LAYERED | TRANSPARENT | TOOLWINDOW
                if (!foreground && name.ToString()=="Tao Thread Event Target" && (GetWindowLongW(hwnd,-20)&flags)==flags) {
                    targets.Add(hwnd);
                    return;
                }
                if ((foreground ? focused : shown).Add(hwnd)) {
                    Console.WriteLine($"测试窗口 PID {pid} · 类 {name} · 当前可见 {IsWindowVisible(hwnd)}");
                }
            } finally { CloseHandle(process); }
        }
        Hook observe = (hook,evt,hwnd,obj,child,thread,time) => {
            if (evt == 3 || (obj == 0 && child == 0)) Check(hwnd, evt == 3);
        };
        var show = SetWinEventHook(0x8002,0x8002,IntPtr.Zero,observe,0,0,0);
        var focus = SetWinEventHook(3,3,IntPtr.Zero,observe,0,0,0);
        var message = Marshal.AllocHGlobal(64);
        try {
            if (show == IntPtr.Zero || focus == IntPtr.Zero) throw new Win32Exception();
            using var node = Process.Start(start);
            if (!AssignProcessToJobObject(job,node.Handle)) throw new Win32Exception();
            var output = node.StandardOutput.BaseStream.CopyToAsync(Console.OpenStandardOutput());
            var errors = node.StandardError.BaseStream.CopyToAsync(Console.OpenStandardError());
            var drain = new Stopwatch();
            Accounting state;
            do {
                while (PeekMessage(message,IntPtr.Zero,0,0,1)) DispatchMessage(message);
                Check(GetForegroundWindow(),true);
                EnumWindows((hwnd,data)=>{if(IsWindowVisible(hwnd)) Check(hwnd,false);return true;},IntPtr.Zero);
                if (!QueryInformationJobObject(job,1,out state,Marshal.SizeOf<Accounting>(),IntPtr.Zero)) throw new Win32Exception();
                if (node.HasExited) drain.Start();
                Thread.Sleep(25);
            } while (state.active != 0 && drain.ElapsedMilliseconds < 10000);
            if (!System.Threading.Tasks.Task.WaitAll(new[]{output,errors},3000)) throw new TimeoutException();
            Console.WriteLine($"桌面检查 · 可见顶层窗口 {shown.Count} · Tao 消息窗 {targets.Count} · 零面积句柄 {empty.Count} · 前台窗口 {focused.Count} · 剩余进程 {state.active}");
            if (node.ExitCode != 0) return node.ExitCode;
            return state.active != 0 || (!headed && (shown.Count != 0 || focused.Count != 0)) ? 1 : 0;
        } finally {
            UnhookWinEvent(show);
            UnhookWinEvent(focus);
            Marshal.FreeHGlobal(message);
            CloseHandle(job);
            GC.KeepAlive(observe);
        }
    }
}
'@
$start = [System.Diagnostics.ProcessStartInfo]::new('node')
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$start.RedirectStandardOutput = $true
$start.RedirectStandardError = $true
$start.WorkingDirectory = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$start.ArgumentList.Add('tests/ui.mjs')
foreach ($arg in $args) { $start.ArgumentList.Add($arg) }
exit [DesktopCheck]::Run($start, ($args -ccontains '--headed'))
