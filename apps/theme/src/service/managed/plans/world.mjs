/** 在顶层文档建立独立租约。默认世界只投影显示数据，控制绑定与历史查询留在隔离世界。 */
export function planWorld(epoch,owner,mount){
  if(window!==window.top||!epoch)return false;
  const root='__codexThemePlans',main=!mount;
  const previous=window[root];
  if(previous&&!previous.stop(previous.epoch))return false;
  const channel='codex-theme-plans-'+epoch,event=main?'message':channel;
  const encoder=new TextEncoder();
  const valid=(s,n)=>typeof s==='string'&&s.length<=n&&!!s.trim();
  const within=s=>typeof s==='string'&&s.length<=32768&&encoder.encode(s).length<=32768;
  let until=0,serial=0,timer,closed=false,parked=false,view;
  // 只读取两种通知的必要字段。再次投影跨世界数据，不信任页面提供的对象。
  function project(host,thread,turn,plan,end){
    if(!valid(host,64)||!valid(thread,100)||!valid(turn,100))return;
    if(end!==null){
      if(['completed','interrupted','failed'].includes(end))return {host,thread,turn,end};
      return;
    }
    if(!Array.isArray(plan)||plan.length>32)return;
    const steps=[];
    for(const {step,status} of plan){
      if(!valid(step,512)||!['pending','inProgress','completed'].includes(status))return;
      steps.push({step,status});
    }
    return {host,thread,turn,plan:steps,end:null};
  }
  function handle(e){
    try{
      if(main){
        if(e.source!==window||e.origin!==location.origin)return;
        const m=e.data;
        if(m?.type!=='mcp-notification'||!alive())return;
        const method=m.method;
        if(method!=='turn/plan/updated'&&method!=='turn/completed')return;
        const p=m.params;
        const row=method==='turn/completed'
          ?project(m.hostId,p.threadId,p.turn.id,null,p.turn.status)
          :project(m.hostId,p.threadId,p.turnId,p.plan,null);
        if(!row)return;
        const detail=JSON.stringify(row);
        if(within(detail))window.dispatchEvent(new CustomEvent(channel,{detail}));
      }else if(view&&alive()&&within(e.detail)){
        const {host,thread,turn,plan,end}=JSON.parse(e.detail);
        const row=project(host,thread,turn,plan,end);
        if(row)view.update(row);
      }
    }catch{/* 损坏或无关的通知不影响宿主。 */}
  }
  function stop(key){
    if(key!==epoch||closed)return false;
    closed=true;
    clearTimeout(timer);
    window.removeEventListener(event,handle);
    view?.close();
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
    park(key,n,token){
      if(key!==epoch||n!==serial||owner!==token||!alive()||(!main&&!view))return false;
      parked=true;view?.pause();arm();
      return true;
    },
    resume(token,previous=[]){
      if(main||!alive())return null;
      if(owner!==token){
        if(!parked||!previous.includes(owner))return null;
        owner=token;
      }
      return [epoch,serial,parked];
    },
    matches(key,n,take=false){
      if(key!==epoch||n!==serial||!alive()||take!==parked)return false;
      if(parked){parked=false;arm()}
      return true;
    },
    renew(key,n){
      if(key!==epoch||!Number.isSafeInteger(n)||n<=serial||!alive())return false;
      serial=n;arm();return true;
    }
  };
  if(!main){
    api.start=()=>{
      if(!alive())return false;
      view??=mount(epoch,alive);
      if(parked){view.reconnect();parked=false;arm()}
      return true;
    };
    api.restore=(key,id,rows)=>key===epoch&&alive()&&view?.restore(id,rows);
  }
  window[root]=api;arm();
  window.addEventListener(event,handle);
  return true;
}
