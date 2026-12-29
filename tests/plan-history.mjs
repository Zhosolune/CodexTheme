// 单窗独立服务验证。计划状态来自第三、四阶段脱敏记录，正文和键都由夹具生成。
import assert from 'node:assert/strict';
import {join} from 'node:path';
import {stat,readFile,writeFile,mkdir} from 'node:fs/promises';
import {setTimeout as delay} from 'node:timers/promises';
import {withHost} from './host.mjs';
import {openClient} from './service-ui.mjs';
import {previewUrl} from './frontend-ui.mjs';
import {prepareCards} from './plan-dom.mjs';
import {store} from './plan-store.mjs';
import {connectHistory} from './plan-history-client.mjs';

process.env.THEME_TEST_PLAN='async';
delete process.env.THEME_TEST_PLAN_RECONNECT;
delete process.env.THEME_TEST_PLAN_FAULT;
const scope={host:'local',thread:'a'};
const steps=code=>[...code].map((x,i)=>({step:'测试步骤 '+i,status:{i:'inProgress',p:'pending',c:'completed'}[x]}));
const row=(turn,revision=1,code='ipp',end=null)=>({turn,plan:steps(code),end,revision});
const complete=['ipp','cip','cci','ccc','completed'];
const settle=p=>p.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))));
const read=(db,turns,thread='a')=>db.send({...scope,thread,op:'read',turns}).then(r=>r.data);
const put=(db,rows)=>db.send({...scope,op:'write',rows});
const pending=async predicate=>{
  for(let i=0;i<150;i++){if(predicate())return;await delay(20)}
  assert.fail('等待事件确认超时');
};

async function fixture(page,thread='a',turn='1'){
  await prepareCards(page,false,{thread,turn,history:400});
}
async function emit(page,events,thread='a'){
  const messages=events.map(([turn,code])=>{
    const end=['failed','completed','interrupted'].includes(code);
    const params=end?{threadId:thread,turn:{id:turn,status:code}}:{threadId:thread,turnId:turn,plan:steps(code)};
    return {type:'mcp-notification',method:end?'turn/completed':'turn/plan/updated',params,hostId:'local',extra:'PRIVATE_FIXTURE_SENTINEL'};
  });
  await page.evaluate(messages=>{
    for(const data of messages)window.dispatchEvent(new MessageEvent(window.__themePlanTrial.epoch+'-input',
      {data,source:window,origin:location.origin}));
  },messages);
}
async function card(page,label,hidden){
  await settle(page);
  const actual=await page.evaluate(()=>[...document.querySelectorAll('[data-plan-card]')].map(c=>[
    c.dataset.end,c.lastChild.hidden,c.lastChild.children.length
  ]));
  const end={回复完成:'completed',中断:'interrupted',失败:'failed',待确认:'unconfirmed'};
  assert.deepEqual(actual,label?[[end[label],hidden,3]]:[]);
}

// 首轮只发送实时事件。一次同步派发保持阶段三的先后顺序，额外检查第四阶段同键跨会话。
async function capture(host,path){
  const client=await openClient(host,{service:false});
  const page=await client.stageZero();
  await fixture(page);
  const link=await connectHistory(page,host.sampleProcess);
  const base=[1,2,3,4,5].flatMap(n=>(n===5?['ipp','interrupted']:complete).map(code=>[String(n),code]));
  await emit(page,base);
  await pending(()=>link.metrics.events===22&&link.metrics.rows>=5);
  await card(page,'回复完成',true);
  await emit(page,complete.map(x=>['1',x]),'b');
  await pending(()=>link.metrics.rows===6);
  const start=performance.now();
  await emit(page,[['6','ipp'],['6','ipp'],['6','cip'],['6','cci']]);
  await pending(()=>link.metrics.rows===7);
  const delayedMs=Math.round(performance.now()-start);
  assert.ok(delayedMs>=490);
  const before=await read(link.db,['1','2','3','4','5','6']);
  assert.deepEqual(before.map(r=>r.end),['completed','completed','completed','completed','interrupted',null]);
  assert.deepEqual(before[5].plan,steps('cci'));
  await emit(page,[['7','ipp'],['7','failed'],['8','ipp'],['8',''],['1','ipp']]);
  await pending(()=>link.metrics.rows===9);
  assert.deepEqual((await read(link.db,['8']))[0].plan,[]);
  assert.equal(link.metrics.events,34);
  assert.ok(!(await readFile(path)).includes('PRIVATE_FIXTURE_SENTINEL'));
  console.log('快照',JSON.stringify({...link.metrics,delayedMs}));
  // 未满 500 ms 即正常关闭，退出流程应先排空最后一份计划。
  await emit(page,[['exit','ipp']]);
  await pending(()=>link.metrics.events===35);
  await link.close();await client.close();
}

// 第二个服务和全新文档只加载请求的历史行，不重新发送计划事件。
async function restore(host){
  const worker=await host.startService();
  const p=await host.browser.newPage();
  await p.goto(previewUrl+'?target=main');
  await fixture(p);
  const link=await connectHistory(p,host.sampleProcess);
  const show=async (thread,turn,label,hidden)=>{
    await fixture(p,thread,turn);
    assert.ok(await link.load(thread,[turn]));
    await card(p,label,hidden);
  };
  await show('a','1','回复完成',true);
  const reads=link.metrics.reads;
  for(let i=0;i<12;i++){
    await p.evaluate(()=>{const d=window.planDOM;d.list.querySelector('[data-content-search-turn-key="1"]').closest('article').remove()});
    await card(p,null);
    await p.evaluate(()=>{const d=window.planDOM;d.composer.before(d.row('1'))});
    await card(p,'回复完成',true);
  }
  assert.equal(reads,link.metrics.reads);
  await p.locator('[data-plan-card] button').click();
  await card(p,'回复完成',false);
  await show('b','1','回复完成',true);
  await show('a','1','回复完成',false);
  await show('a','5','中断',false);
  await show('a','6','待确认',false);
  await show('a','7','失败',false);
  await show('a','8',null);
  await show('a','exit','待确认',false);
  await show('b','1','回复完成',true);
  await show('c','1',null);
  assert.equal(link.metrics.events,0);
  assert.equal(link.metrics.batches,0);
  assert.equal(await link.call('window.__themePlanTrial.stats().writes'),0);
  // 在旧查询应用之前换页，或收到新的实时状态。
  assert.equal(await link.load('a',['1'],()=>show('b','1','回复完成',true)),false);
  await fixture(p,'a','6');
  await link.load('a',['6'],()=>emit(p,[['6','ccc'],['6','completed']]));
  await card(p,'回复完成',true);
  await pending(()=>link.metrics.rows===1);
  assert.equal((await read(link.db,['6']))[0].end,'completed');
  console.log('历史恢复通过，虚拟往返 12 次，额外读取 0 次');
  await link.close();
  await p.close();
  return worker;
}

// 隔离键、原子性、重复包、过期包、终态和空计划都在真实测试服务上检查。
async function consistency(child){
  const db=store(child);
  assert.equal((await put(db,[row('1',100)])).data,0);
  assert.equal((await put(db,[row('9',2)])).data,1);
  for(const n of [2,1])assert.equal((await put(db,[row('9',n,'ccc')])).data,0);
  assert.equal((await put(db,[row('9',3),row('bad',2,'x')])).error,true);
  assert.equal((await read(db,['9']))[0].revision,2);
  assert.equal((await put(db,[row('bad',1,'p'.repeat(33))])).error,true);
  assert.equal((await put(db,[{...row('bad'),body:'禁止落盘'}])).error,true);
  assert.equal((await put(db,[row('8',1)])).data,0);
  assert.deepEqual((await db.send({...scope,host:'other',op:'read',turns:['1']})).data,[]);
  const other=store(child,'other');
  assert.deepEqual(await read(other,['1']),[]);
  other.close();
  console.log('归属隔离、乱序、终态保护、删除标记和事务回滚通过');
  return db;
}
function summary(samples){
  const sorted=samples.slice().sort((a,b)=>a-b);
  const middle=Math.floor(sorted.length/2);
  const median=(sorted[middle]+sorted[sorted.length-1-middle])/2;
  return {n:sorted.length,median,p95:sorted[Math.ceil(.95*sorted.length)-1],max:sorted.at(-1)};
}

// 使用页面时钟从新列表插入开始，到第一个可见且终态文本匹配的帧回调为止。
async function switchTiming(page){
  const samples=[];
  for(let i=0;i<22;i++){
    const turn=i%2?'1':'5';
    await page.evaluate(turn=>{
      window.historySample=new Promise((resolve,reject)=>{
        const root=window.planDOM.scope;
        const timer=setTimeout(()=>{observer.disconnect();reject(Error('历史卡片未显示'))},3000);
        const observer=new MutationObserver(()=>{
          const list=root.querySelector('[data-plan-timeline]');
          const target=list?.querySelector('[data-content-search-turn-key="'+turn+'"]');
          if(!target)return;
          observer.disconnect();
          const start=performance.now();
          function sample(){
            const card=target.querySelector('[data-plan-card]');
            if(card?.dataset.end===(turn==='1'?'completed':'interrupted')){
              const a=card.getBoundingClientRect(),b=list.getBoundingClientRect();
              if(a.height&&a.bottom>b.top&&a.top<b.bottom){
                clearTimeout(timer);resolve(Math.round((performance.now()-start)*1000));return;
              }
            }
            if(target.isConnected&&performance.now()-start<3000)requestAnimationFrame(sample);
          }
          requestAnimationFrame(sample);
        });
        observer.observe(root,{childList:true});
      });
    },turn);
    await fixture(page,'a',turn);
    const sample=await page.evaluate(()=>window.historySample);
    if(i>=2)samples.push(sample);
  }
  console.log('历史行重挂微秒',JSON.stringify(summary(samples)));
}
// 计时从管道发出前开始，分别保留服务处理时长与往返时长。容量按实际文件字节计。
async function measure(db,path){
  const stats={};
  const group={host:'local',thread:'bench'};
  for(const [name,n] of [['single',1],['batch',16],['read',16]]){
    const server=[],total=[];
    for(let i=0;i<110;i++){
      const rows=Array.from({length:n},(_,j)=>row(name+j,i+1,i%2?'cip':'cci'));
      const req=name==='read'?{...group,op:'read',turns:rows.map((_,j)=>'batch'+j)}:{...group,op:'write',rows};
      const start=performance.now(),res=await db.send(req),cost=Math.round((performance.now()-start)*1000);
      assert.equal(name==='read'?res.data.length:res.data,n);
      if(i>=10){server.push(res.us);total.push(cost)}
    }
    stats[name]={server:summary(server),total:summary(total)};
  }
  const size=async()=>(await stat(path)).size;
  const start=await size();
  for(let i=0;i<320;i++){
    const rows=Array.from({length:32},(_,j)=>row(String(i*32+j),1,'ccc','completed'));
    assert.equal((await db.send({...group,op:'write',rows})).data,rows.length);
  }
  const end=await size();
  const full=[];
  for(let i=0;i<100;i++){
    const result=await db.send({...group,op:'read',turns:Array.from({length:16},(_,j)=>String(i*100+j))});
    assert.equal(result.data.length,16);full.push(result.us);
  }
  console.log('计量微秒',JSON.stringify({...stats,bytes:{start,end,rows:10240},readLarge:summary(full)}));
}

const isolated={edge:true,service:true,sampling:true};
let database;
await withHost(isolated,async host=>{
  const path=join(host.folder,'.local','data','task-plans.db');
  await capture(host,path);
  const worker=await restore(host);
  const db=await consistency(host.sampleProcess);
  if(process.argv.includes('--measure'))await measure(db,path);
  const held=await db.send({...scope,op:'hold',rows:[row('9',3,'ccc','completed'),row('uncommitted')]});
  assert.ok(held.held);
  db.close();
  await worker.crash();
  const fresh=await host.startService();
  // 上次异常退出会留下 enabled。等新进程完成实际页面配对，避免把旧标记当作就绪。
  const witness=await host.browser.newPage();
  await witness.goto(previewUrl+'?target=main');
  await witness.waitForFunction(()=>!!window.__themePlanTrial,undefined,{timeout:12000});
  const reopened=store(host.sampleProcess);
  assert.deepEqual(await read(reopened,['9','uncommitted']),[row('9',2)]);
  assert.equal((await read(reopened,['6']))[0].end,'completed');
  reopened.close();await fresh.stop();await witness.close();
  database=await readFile(path);
  console.log('写事务刷出脏页后中断，重启只恢复已提交记录');
});

// 上一轮浏览器与配置文件均已销毁。只迁入关闭后的数据库，验证另一安装根的自动恢复。
await withHost(isolated,async host=>{
  const dir=join(host.folder,'.local','data');
  await mkdir(dir,{recursive:true});
  await writeFile(join(dir,'task-plans.db'),database,{flag:'wx'});
  database=null;
  const client=await openClient(host,{service:false});
  const page=await client.stageZero();
  await fixture(page);
  const link=await connectHistory(page,host.sampleProcess);
  const start=performance.now();
  await link.call('window.historyView.observe()');
  await page.locator('[data-plan-card]').waitFor({timeout:3000});
  await card(page,'回复完成',true);
  const coldMs=Math.round(performance.now()-start);
  assert.equal(await link.call('window.__themePlanTrial.stats().writes'),0);
  await emit(page,[['1','ipp']]);
  await card(page,'回复完成',true);
  await fixture(page,'a','9');
  await page.getByText(/待确认/).waitFor({timeout:3000});
  await card(page,'待确认',false);
  await fixture(page,'a','5');
  await page.locator('[data-plan-card] button').filter({hasText:'中断'}).waitFor({timeout:3000});
  await card(page,'中断',false);
  assert.deepEqual([link.metrics.reads,link.metrics.events,link.metrics.batches],[3,0,0]);
  // 重启后有时只收到终态，仍要保留已恢复的最后一份计划。
  await fixture(page,'a','9');
  await page.getByText(/待确认/).waitFor({timeout:3000});
  await emit(page,[['9','interrupted']]);
  await card(page,'中断',false);
  await pending(()=>link.metrics.rows===1);
  assert.deepEqual(await read(link.db,['9']),[row('9',3,'ipp','interrupted')]);
  await fixture(page,'a','exit');
  await page.getByText(/待确认/).waitFor({timeout:3000});
  await emit(page,[['exit','']]);
  await card(page,null);
  await pending(()=>link.metrics.rows===2);
  assert.deepEqual((await read(link.db,['exit']))[0].plan,[]);
  if(process.argv.includes('--measure'))await switchTiming(page);
  console.log('全新浏览器仅凭数据库自动恢复，迟到计划未覆盖历史终态',{coldMs});
  await link.close();await client.close();
});
