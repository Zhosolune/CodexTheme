// 仅供隔离 Edge 回放。两个世界执行同一个自包含函数，绝不订阅真实业务消息。
export function planWorld(epoch,main,receive,owner){
  const root='__themePlanTrial';
  if(window!==window.top||window[root]||!epoch)return false;
  const input=epoch+'-input',output=epoch+'-summary';
  const states=new Map(),ended=new Set(),encode=new TextEncoder();
  const waiting=new Set();
  const counts={forward:0,updates:0,duplicates:0,writes:0,ends:0,removed:0,changedRows:0,rejected:0};
  let total=0,until=0,serial=0,timer,closed=false,cut=false,cards,snapshot;
  const limit=32768,maxBytes=262144;
  const id=(s,n)=>typeof s==='string'&&s.length<=n&&!!s.trim();
  const exact=(x,keys)=>Object.keys(x).length===keys.length&&keys.every(k=>Object.hasOwn(x,k));

  // 白名单重建，先检查规模再编码。不得展开宿主对象或读取无关字段。
  function project(raw){
    if(!main&&raw.epoch!==epoch)return;
    const {hostId,threadId,turnId,kind}=raw;
    if(!id(hostId,64)||!id(threadId,100)||!id(turnId,100))return;
    const head={epoch,hostId,threadId,turnId,kind};
    if(kind==='end'){
      if(!['completed','interrupted','failed'].includes(raw.status))return;
      if(!main&&!exact(raw,[...Object.keys(head),'status']))return;
      return {...head,status:raw.status};
    }
    if(kind!=='plan'||!Array.isArray(raw.plan))return;
    const length=raw.plan.length;
    if(!Number.isSafeInteger(length)||length<0||length>32)return;
    if(!main&&!exact(raw,[...Object.keys(head),'plan']))return;
    const plan=[];
    for(let i=0;i<length;i++){
      const item=raw.plan[i],{step,status}=item;
      if(!id(step,512)||!['pending','inProgress','completed'].includes(status))return;
      if(!main&&!exact(item,['step','status']))return;
      plan.push({step,status});
    }
    return {...head,plan};
  }

  // 两侧独立限额。默认侧仅保存标识、占用和终态，不保留任何步骤正文。
  function apply(x){
    if(!x){counts.rejected++;return}
    const json=JSON.stringify(x),size=encode.encode(json).length;
    if(size>limit){counts.rejected++;return}
    const k=JSON.stringify([x.hostId,x.threadId,x.turnId]),old=states.get(k);
    if(old?.end||ended.has(k))return;
    // 上次进程保存的未决计划可能只等到终态。默认世界仅接收当前视口的键。
    const historical=!old&&(x.kind==='end'||!x.plan.length);
    let restored;
    if(historical){
      if(main){
        if(!waiting.delete(k))return;
      }else{
        restored=cards?.finishHistory?.(k,x.status);
        if(!restored)return;
      }
    }
    if(x.kind==='end'){
      if(old)old.end=x.status;
      ended.add(k);
      if(ended.size>64)ended.delete(ended.values().next().value);
      counts.ends++;
    }else if(!x.plan.length){
      if(old)total-=old.size;
      states.delete(k);counts.removed++;
    }else{
      // 已结束的缓存可以淘汰，活跃轮次不因无关突发被挤掉。
      const needed=total-(old?.size??0)+size;
      if((!old&&states.size>=32)||needed>maxBytes){
        // 默认侧若拒绝输入，隔离侧收不到摘要。先验证可回收额度，避免单侧提前淘汰。
        const evict=[];
        let freed=0;
        for(const [key,value] of states){
          if(!value.end)continue;
          evict.push(key);freed+=value.size;
          if(needed-freed<=maxBytes)break;
        }
        if(!evict.length||needed-freed>maxBytes){counts.rejected++;return}
        for(const key of evict){states.delete(key);cards?.change(key)}
        total-=freed;
      }
      counts.updates++;
      if(!main){
        let changed=0;
        for(let i=0;i<Math.max(old?.plan.length??0,x.plan.length);i++){
          const a=old?.plan[i],b=x.plan[i];
          if(a?.step!==b?.step||a?.status!==b?.status)changed++;
          else x.plan[i]=a;
        }
        if(!changed){counts.duplicates++;return}
        counts.changedRows+=changed;
      }
      total+=size-(old?.size??0);
      states.set(k,main?{size}:{size,plan:x.plan,manual:old?.manual});
    }
    if(main){
      counts.forward++;
      window.dispatchEvent(new CustomEvent(output,{detail:json}));
    }else{
      counts.writes++;
      if(!historical)cards?.change(k);
      // 仅转交隔离侧实际接受的变更，区分空计划和容量淘汰。
      snapshot?.(k,restored?.row??states.get(k));
    }
  }
  function handle(e){
    if(!alive())return;
    try{
      if(!main){
        const s=e.detail;
        if(typeof s!=='string'||s.length>limit||encode.encode(s).length>limit){counts.rejected++;return}
        apply(project(JSON.parse(s)));return;
      }
      if(e.source!==window||e.origin!==location.origin)return;
      const m=e.data;
      if(m?.type!=='mcp-notification')return;
      const method=m.method;
      if(method!=='turn/plan/updated'&&method!=='turn/completed')return;
      const p=m.params,base={hostId:m.hostId,threadId:p.threadId};
      apply(project(method==='turn/completed'?
        {...base,kind:'end',turnId:p.turn.id,status:p.turn.status}:
        {...base,kind:'plan',turnId:p.turnId,plan:p.plan}));
    }catch{counts.rejected++}
  }

  // 不信任共享标记。截止时间已过时，先自清，随后到达的续期和事件全部拒绝。
  const event=main?input:output;
  function stop(token){
    if(token!==epoch||closed)return false;
    closed=true;
    clearTimeout(timer);window.removeEventListener(event,handle);
    cards?.close();snapshot=undefined;
    states.clear();ended.clear();waiting.clear();total=0;
    if(window[root]===api)delete window[root];
    return true;
  }
  function alive(){
    if(closed)return false;
    if(performance.now()<until)return true;
    stop(epoch);return false;
  }
  function expire(){
    if(alive())timer=setTimeout(expire,Math.ceil(until-performance.now()));
  }
  function arm(){
    clearTimeout(timer);until=performance.now()+20000;
    timer=setTimeout(expire,20000);
  }
  const api={
    epoch,stop,
    // 仅隔离侧持有原服务归属。短断连后分别检查两侧，不交接正文。
    resume(token){return !main&&owner===token&&alive()?[epoch,serial]:null},
    matches(key,n){return alive()&&key===epoch&&n===serial},
    renew(token,n){
      if(!alive()||token!==epoch||!Number.isSafeInteger(n)||n<=serial)return false;
      // 试验故障注入，只丢弃本侧续期，不改变现有主题控制器的应答。
      if(!cut){serial=n;arm()}
      return true;
    },
    cut(){cut=true;return until-performance.now()},
    watchHistory(host,thread,turns){
      if(!main||!alive()||!id(host,64)||!id(thread,100)||!Array.isArray(turns)||
        turns.length>32||!turns.every(x=>id(x,100)))return false;
      waiting.clear();
      for(const turn of turns)waiting.add(JSON.stringify([host,thread,turn]));
      return true;
    },
    // 仅由隔离测试驱动在指定夹具内挂载，复用原有异步合批续期。
    mount(factory,onSnapshot){
      if(main||cards||!alive())return false;
      cards=factory(states,alive);
      snapshot=onSnapshot;
      for(const key of states.keys())cards.change(key);
      return true;
    },
    stats(){return {...counts,bytes:total,entries:states.size,tombstones:ended.size,serial,closed,cards:cards?.stats()}},
    // 只有测试驱动传入已知的合成标识；没有窗口间状态传输。
    view(host,thread,turn){
      if(main||!alive())return null;
      const s=states.get(JSON.stringify([host,thread,turn]));
      return s?{plan:s.plan,end:s.end??null,fold:s.end==='completed'&&s.plan.every(p=>p.status==='completed')}:null;
    }
  };
  window[root]=api;arm();
  if(receive)window.addEventListener(event,handle);
  return true;
}
