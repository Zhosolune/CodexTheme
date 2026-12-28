import assert from 'node:assert/strict';

// 同一段测试代码分别在两个世界运行，不订阅真实 message，不将原始载荷带出页面。
export function receiver(group,main,channel,render){
  const input=channel+'-input',summary=channel+'-summary',epoch=1;
  const cache=new Map(),seen=new Set(),ended=new Set(),listeners=[];
  const counts={read:0,forward:0,updates:0,ends:0,writes:0};
  const valid=(s,n)=>typeof s==='string'&&s.length<=n&&s.trim().length>0;
  const exact=(obj,names)=>Object.keys(obj).length===names.length&&names.every(k=>Object.hasOwn(obj,k));
  const statuses=['completed','failed','interrupted'];
  const steps=['completed','inProgress','pending'];
  // 两端都重新核验字段，长度上限之后才计算总量。
  function project(data,wire){
    if(!data||data.epoch!==epoch||!valid(data.hostId,64)||!valid(data.threadId,100)||!valid(data.turnId,100))return;
    const {hostId,threadId,turnId,kind}=data;
    const id={epoch,hostId,threadId,turnId,kind};
    if(kind==='end'){
      if(!statuses.includes(data.status)||wire&&!exact(data,[...Object.keys(id),'status']))return;
      return {...id,status:data.status};
    }
    if(kind!=='plan'||!Array.isArray(data.plan)||data.plan.length>32||wire&&!exact(data,[...Object.keys(id),'plan']))return;
    const plan=[];
    for(const item of data.plan){
      const {step,status}=item;
      if(!valid(step,512)||!steps.includes(status)||wire&&!exact(item,['step','status']))return;
      plan.push({step,status});
    }
    const snap={...id,plan};
    if(new TextEncoder().encode(JSON.stringify(snap)).length>32768)return;
    return snap;
  }
  const key=d=>JSON.stringify([d.hostId,d.threadId,d.turnId]);
  function apply(d){
    const k=key(d),prev=cache.get(k);
    if(prev?.terminal)return;
    if(d.kind==='end'){
      if(!prev)return;
      counts.ends++;
      prev.terminal=d.status;
      prev.complete=d.status==='completed'&&prev.plan.every(x=>x.status==='completed');
    }else{
      counts.updates++;
      if(!d.plan.length){if(!cache.delete(k))return}
      else{
        if(prev&&JSON.stringify(prev.plan)===JSON.stringify(d.plan))return;
        cache.set(k,{plan:d.plan,complete:false});
      }
    }
    counts.writes++;
    render?.(d,cache.get(k));
  }
  function listen(name,fn){
    const handle=e=>{try{fn(e)}catch{/* 单条异常载荷不得打断后续回放。 */}};
    window.addEventListener(name,handle);
    listeners.push(()=>window.removeEventListener(name,handle));
  }
  if(main)listen(input,e=>{void e.data?.type});
  if(group==='D'&&!main)listen(summary,e=>{
    if(typeof e.detail!=='string'||e.detail.length>32768)return;
    const d=project(JSON.parse(e.detail),true);
    if(d)apply(d);
  });
  if(main?group==='D':['B','C'].includes(group))listen(input,e=>{
    if(e.source!==window||e.origin!==location.origin)return;
    counts.read++;
    if(group==='B')return;
    const msg=e.data;
    if(msg?.type!=='mcp-notification')return;
    const end=msg.method==='turn/completed';
    if(!end&&msg.method!=='turn/plan/updated')return;
    const p=msg.params;
    const d=project({epoch,hostId:msg.hostId,threadId:p.threadId,turnId:end?p.turn.id:p.turnId,
      kind:end?'end':'plan',...(end?{status:p.turn.status}:{plan:p.plan})},false);
    if(!d)return;
    if(!main)return apply(d);
    const k=key(d);
    if(ended.has(k)||end&&!seen.has(k))return;
    if(end)ended.add(k);
    if(end||!d.plan.length)seen.delete(k);else seen.add(k);
    counts.forward++;
    window.dispatchEvent(new CustomEvent(summary,{detail:JSON.stringify(d)}));
  });
  return {
    result:()=>({...counts,states:[...cache.values()].map(x=>[x.plan.map(y=>y.status),x.terminal??null,x.complete])}),
    clear(){cache.clear();seen.clear();ended.clear();for(const k of Object.keys(counts))counts[k]=0},
    close(){for(const remove of listeners)remove();this.clear()}
  };
}

// 仅在默认世界生成测试输入，批量基准复用预构造对象，计时包含新建事件和同步分发。
export function source(channel){
  const send=data=>window.dispatchEvent(new MessageEvent(channel+'-input',{data,source:window,origin:location.origin}));
  const wrap=(params,method='turn/plan/updated')=>({type:'mcp-notification',hostId:'local',method,params});
  const plan=(n,done=0,threadId='a',turnId='1')=>wrap({threadId,turnId,plan:Array.from({length:n},(_,i)=>({
    step:'检查阶段 '+(i+1),status:i<done?'completed':i===done?'inProgress':'pending'
  }))});
  const end=(status,id='1')=>wrap({threadId:'a',turn:{id,status}},'turn/completed');
  const other=data=>wrap(data,'item/agentMessage/delta');
  const sample=plan(6,2);
  const size=o=>new TextEncoder().encode(JSON.stringify(o)).length;
  for(const item of sample.params.plan)item.step+=' · 验证测试计划';
  sample.params.plan[0].step+='x'.repeat(573-size(sample));
  const pad=(o,bytes)=>{o.params.padding='x'.repeat(bytes-size(o)-13);return o};
  const small=pad(other({delta:'字'}),297);
  const object=n=>other({items:Array.from({length:n},(_,id)=>({id,text:'x'.repeat(n===128?512:1024)}))});
  let batch;
  return {
    probe(){
      let reads=0;
      send(other({get unused(){reads++;return 42}}));
      return reads;
    },
    sequence(index){
      send([plan(2),plan(2,1),plan(3,1),plan(3,1),plan(2,0,'b'),plan(1,0,'a','2'),plan(3,3),
        plan(33),plan(1,0,''),other({}),wrap({threadId:'a',turnId:'1',plan:[{step:'错误',status:'unknown'}]})][index]);
    },
    edgeCases(){
      send(end('completed'));
      send(plan(1,1));
      send(wrap({threadId:'a',turnId:'1',turn:{status:'completed'}},'turn/completed'));
      send(wrap({threadId:'a',turn:{id:'1'},plan:[]}));
      send(end('unknown'));
      send(plan(1,0,'a','2'));send(end('failed','2'));
      send(plan(1,0,'a','3'));send(end('interrupted','3'));
      send(plan(1,0,'a','4'));send(end('completed','4'));
      send(plan(1,0,'a','5'));send(plan(0,0,'a','5'));send(end('completed','5'));
      send(plan(1,0,'a','6'));send(end('completed'));send(end('failed'));send(plan(1));
      const tooBig=plan(32);for(const x of tooBig.params.plan)x.step='汉'.repeat(512);
      send(tooBig);send(plan(1,0,'a','x'.repeat(101)));
      send(wrap({threadId:'a',turnId:'1',plan:[{step:'x'.repeat(513),status:'pending'}]}));
      send(other({get unused(){throw Error('无关字段')}}));
      const forward=d=>window.dispatchEvent(new CustomEvent(channel+'-summary',{detail:JSON.stringify(d)}));
      const wrong={epoch:0,kind:'plan',hostId:'local',threadId:'a',turnId:'7',plan:plan(1).params.plan};
      forward(wrong);forward({...wrong,epoch:1,extra:true});
    },
    boundaries(){
      const max=plan(32,0,'t'.repeat(100),'i'.repeat(100));
      max.hostId='h'.repeat(64);
      for(const x of max.params.plan)x.step='x'.repeat(512);
      send(max);
      send({...max,hostId:'h'.repeat(65)});
      send({...max,hostId:' '});
      send(plan(1,0,'t'.repeat(101)));send(plan(1,0,'a',''));
      send(plan(1,0,'a','b'));
      const item=plan(2,0,'a','b');
      send(item);item.params.plan.reverse();send(item);
      item.params.plan[1].step='改名';send(item);
      send({...item,hostId:'remote'});
      send(plan(0,0,'a','b'));
      send(other({}));
      window.dispatchEvent(new MessageEvent(channel+'-input',{data:max,source:null,origin:location.origin}));
      window.dispatchEvent(new MessageEvent(channel+'-input',{data:max,source:window,origin:'https://invalid.invalid'}));
    },
    prepare(name){
      const map={small:()=>[small],sparse:()=>[...Array(499).fill(small),sample],
        text64:()=>[other({delta:'x'.repeat(65536)})],object64:()=>[object(128)],
        text1m:()=>[other({delta:'x'.repeat(1048576)})],object1m:()=>[object(1024)],plan:()=>[sample],
        burst:()=>[...Array(488).fill(small),...Array(10).fill(object(128)),object(1024),sample]};
      batch=map[name]();
      return [...new Set(batch.map(size))];
    },
    run(n){
      const start=performance.now();
      for(let i=0;i<n;i++)send(batch[i%batch.length]);
      return performance.now()-start;
    }
  };
}

// 第 1 版场景固定 UTF-8 JSON 字节数，count 为 A/B/D 批量，direct 为较慢的 C 组批量。
const workloads={
  small:{count:5000,bytes:[297]},sparse:{count:5000,bytes:[297,573]},
  text64:{count:2048,direct:256,bytes:[65637]},object64:{count:2048,direct:256,bytes:[68214]},
  text1m:{count:1920,direct:24,bytes:[1048677]},object1m:{count:1920,direct:24,bytes:[1070094]},
  plan:{count:1600,bytes:[573]},burst:{count:2000,bytes:[297,68214,1070094,573]}
};
const order=['ABDC','BCAD','CDBA','DACB'];

// 计数与状态由测试驱动独立判定。错误只含合成数据。
async function check(group,main,isolated){
  const active='CD'.includes(group);
  const getter=await main('fixture.probe()');
  assert.equal(getter,group==='C'?1:0,'无关对象读取次数变化，复核浏览器跨世界复制机制：'+group);
  const reset=async()=>{await main('listener.clear()');await isolated('listener.clear()')};
  await reset();
  // 前七条有效，第四条重复。每条输入均核验，不允许两次错误相互抵消。
  const writes=[1,2,3,3,4,5,6,6,6,6,6];
  for(const [i,count] of writes.entries()){
    await main(`fixture.sequence(${i})`);
    const current=await isolated('listener.result()');
    assert.equal(current.updates,active?Math.min(i+1,7):0);
    assert.equal(current.writes,active?count:0);
    assert.equal(await main('listener.result().forward'),group==='D'?Math.min(i+1,7):0);
  }
  const x=await isolated('listener.result()'),y=await main('listener.result()');
  assert.equal(group==='D'?y.read:x.read,group==='A'?0:11);
  assert.equal(y.forward,group==='D'?7:0);
  assert.equal(x.updates,active?7:0);
  assert.equal(x.writes,active?6:0);
  const done='completed',running='inProgress';
  assert.deepEqual(x.states,active?[[[done,done,done],null,false],[[running,'pending'],null,false],[[running],null,false]]:[]);
  await reset();
  await main('fixture.edgeCases()');
  const ends=await isolated('listener.result()');
  assert.equal(ends.ends,active?4:0);
  assert.equal((await main('listener.result()')).forward,group==='D'?11:0);
  assert.deepEqual(ends.states,active?[[[done],done,true],[[running],'failed',false],[[running],'interrupted',false],
    [[running],done,false],[[running],null,false]]:[]);
  await reset();
  await main('fixture.boundaries()');
  const bounds=await isolated('listener.result()');
  assert.equal(bounds.updates,active?7:0);
  assert.equal(bounds.writes,active?7:0);
  assert.equal(await main('listener.result().forward'),group==='D'?7:0);
  assert.deepEqual(bounds.states,active?[[[running,...Array(31).fill('pending')],null,false],
    [['pending',running],null,false]]:[]);
}

// 每组独立安装和撤销，复用同一份载荷。跨世界只传精简 JSON。
async function runReplay(evaluate,isolatedId,benchmark){
  const key=JSON.stringify('theme-replay-'+crypto.randomUUID());
  const call=(id,expr)=>evaluate(id,`(()=>{const {listener,fixture}=window[${key}];return ${expr}})()`);
  const main=expr=>call(undefined,expr),isolated=expr=>call(isolatedId,expr);
  const rows=[];
  async function withGroup(g,fn){
    try{
      for(const id of [isolatedId,undefined]){
        await evaluate(id,`void (window[${key}]={listener:(${receiver})("${g}",${id===undefined},${key}),
          fixture:${id===undefined?'('+source+')('+key+')':'null'}})`);
      }
      await fn();
    }finally{
      for(const id of [undefined,isolatedId])await evaluate(id,`window[${key}]?.listener.close();delete window[${key}]`);
    }
  }
  for(const g of 'ABCD')await withGroup(g,()=>check(g,main,isolated));
  if(!benchmark)return;
  timing:for(const [name,{count,direct,bytes}] of Object.entries(workloads)){
    for(let round=-1;round<20;round++){
      const sequence=order[(round+4)%4];
      for(const group of sequence){
        const n=group==='C'&&direct?direct:count;
        const row={name,group,round,sequence,n};
        try{
          await withGroup(group,async()=>{
            row.bytes=await main(`fixture.prepare("${name}")`);
            assert.deepEqual(row.bytes,bytes);
            row.ms=await main(`fixture.run(${n})`);
            const expected=name==='plan'?n:name==='sparse'||name==='burst'?n/500:0;
            const x=await isolated('listener.result()'),y=await main('listener.result()');
            Object.assign(row,{updates:x.updates,forward:y.forward,writes:x.writes});
            assert.equal(y.forward,group==='D'?expected:0);
            assert.equal(x.updates,'CD'.includes(group)?expected:0);
            assert.equal(x.writes,Number(x.updates>0));
            assert.equal(x.states.length,Number(x.updates>0));
          });
          if(round>=0)rows.push(row);
        }catch(error){
          row.error=error.code==='ERR_ASSERTION'?'校验失败':error.message.includes('超时')?'超时':'会话异常';
          rows.push(row);
          if(row.error!=='校验失败')break timing;
        }
      }
    }
  }
  return {version:1,rows,summary:summarize(rows)};
}

// 配对使用同一轮的单位耗时，混合突发额外保留整批毫秒数。
export function summarize(rows){
  const result={};
  for(const name of Object.keys(workloads)){
    const scene=rows.filter(x=>x.name===name);
    const values=g=>new Map(scene.filter(x=>!x.error&&x.group===g&&x.round>=0)
      .map(x=>[x.round,name==='burst'?x.ms:x.ms*1000/x.n]));
    const c=values('C'),d=values('D');
    const pairs=[...d].filter(([i])=>c.has(i)).map(([i,v])=>v-c.get(i));
    const wins=pairs.filter(x=>x<0).length;
    const item=result[name]={unit:name==='burst'?'ms/batch':'us/event',wins,
      winRate:pairs.length?wins/pairs.length:null,ties:pairs.filter(x=>x===0).length,
      pairs:pairs.length,missing:20-pairs.length,failures:scene.filter(x=>x.error).length};
    for(const g of 'ABCD'){
      const a=[...values(g).values()].sort((a,b)=>a-b),n=a.length;
      item[g]=n?{n,median:(a[(n-1)>>1]+a[n>>1])/2,p95:a[Math.ceil(0.95*n)-1],max:a.at(-1)}:null;
    }
  }
  return result;
}

/** 在已选定的隔离测试页上创建具名世界，复用同一套确定性事件和可选计时。 */
export async function replayPlans(send,benchmark=false){
  const {frameTree:{frame}}=await send('Page.getFrameTree');
  const {executionContextId}=await send('Page.createIsolatedWorld',{frameId:frame.id,worldName:'CodexThemeReplay'});
  const evaluate=async(contextId,expression)=>{
    const {result,exceptionDetails}=await send('Runtime.evaluate',{contextId,expression,returnByValue:true});
    assert.ok(!exceptionDetails,exceptionDetails?.exception?.description??'清单试验执行失败');
    return result.value;
  };
  return runReplay(evaluate,executionContextId,benchmark);
}
