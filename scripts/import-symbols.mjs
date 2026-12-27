// 从指定的 Symbols 扩展目录更新内置快照。运行、构建和测试不依赖该目录。
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';

const source=process.argv[2];
assert.ok(source,'用法：node scripts/import-symbols.mjs <Symbols 扩展目录>');
const read=name=>readFileSync(join(source,name),'utf8').replaceAll('\r\n','\n').trimEnd();
const meta=JSON.parse(read('package.json'));
assert.equal(meta.publisher+'.'+meta.name,'miguelsolorio.symbols');
assert.equal(meta.license,'MIT');
const license=read('LICENSE');
assert.match(license,/MIT License[\s\S]+Copyright .*Miguel Solorio/);
assert.ok(!license.includes('*/'));
const theme=JSON.parse(read('src/symbol-icon-theme.json'));
const images=Object.create(null);
for(const [id,{iconPath}] of Object.entries(theme.iconDefinitions)){
  // 映射中部分 Redux 路径有尾空格。只接受扩展自身的静态矢量资源。
  const path=iconPath.trim();
  assert.match(path,/^\.\/icons\/(files|folders)\/[\w.-]+\.svg$/);
  assert.match(id,/^[\w-]+$/);
  const svg=read('src/'+path);
  assert.match(svg,/<svg\b/);
  assert.doesNotMatch(svg,/<script|<foreignObject|\son\w+\s*=|href="(?!#|data:image)|url\((?!#)/i);
  images[id]=Buffer.from(svg).toString('base64');
}

// 上游 0.0.21 的 less 和 yml 有悬空别名，沿用同一主题中的有效定义。
function mapping(entries){
  const result=Object.create(null);
  for(const [name,id] of Object.entries(entries)){
    const key=name.toLowerCase();
    const target=images[id]?id:({less:'brackets-sky',yml:'yaml'})[id];
    assert.ok(images[target],name+' 缺少图标 '+id);
    assert.ok(!result[key]||result[key]===target,'大小写重复映射 '+name);
    result[key]=target;
  }
  return result;
}
const data={version:meta.version,file:theme.file,folder:theme.folder,
  names:mapping(theme.fileNames),extensions:mapping(theme.fileExtensions),
  languages:mapping(theme.languageIds),folders:mapping(theme.folderNames),images};
const credit='Symbols '+meta.version+' · https://github.com/miguelsolorio/vscode-symbols';
const notice=new URL('../docs/主题许可.txt',import.meta.url);
const labels=new URL('../packages/theme-core/file-labels.mjs',import.meta.url);
const begin='  // Symbols 自动生成区，由 scripts/import-symbols.mjs 更新。';
const body=readFileSync(labels,'utf8');
assert.ok(body.includes(begin));
// 保持工厂函数可独立序列化，常驻服务和离线预览均无需模块加载器。
const json=JSON.stringify(data,null,2).replaceAll('<','\\u003c');
const section=credit+'\n\n'+license;
const notices=readFileSync(notice,'utf8');
const previous=/^Symbols [\d.]+ · https:\/\/github\.com\/miguelsolorio\/vscode-symbols\n\nMIT License\n[\s\S]*?SOFTWARE\./m;
const updated=previous.test(notices)?notices.replace(previous,()=>section):notices.trimEnd()+'\n\n'+section+'\n';
writeFileSync(labels,body.slice(0,body.indexOf(begin))+begin+'\n  /* '+section+'\n  */\n  function catalog(){return '+json+'}\n}\n');
writeFileSync(notice,updated);
console.log(credit,Object.keys(images).length+' 个图标');
