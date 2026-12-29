// 测试专用的串行请求管道。只发送白名单快照，禁止并发串包或超时后复用旧响应。
import {createInterface} from 'node:readline';

/** 为当前测试子进程建立独立会话，账号标识由测试驱动指定。 */
export function store(child,account='fixture'){
  const input=createInterface({input:child.stderr,crlfDelay:Infinity});
  let tail=Promise.resolve(),closed=false;
  async function request(data){
    if(closed)throw Error('管道已断开');
    const result=new Promise((resolve,reject)=>{
      const timer=setTimeout(()=>finish(Error('历史管道超时')),5000);
      function finish(error,value){
        clearTimeout(timer);
        input.off('line',onLine);input.off('close',onClose);
        if(error){closed=true;reject(error)}else resolve(value);
      }
      const onClose=()=>finish(Error('测试服务退出'));
      function onLine(line){
        if(line==='HISTORY_HOLD'&&data.op==='hold')return finish(null,{held:true});
        if(!line.startsWith('HISTORY_REPLY '))return;
        try{finish(null,JSON.parse(line.slice(14)))}catch{finish(Error('历史应答无效'))}
      }
      input.on('line',onLine);input.once('close',onClose);
    });
    child.stdin.write('history '+JSON.stringify({...data,account})+'\n');
    return result;
  }
  return {
    send(data){const p=tail.then(()=>request(data));tail=p.catch(()=>{});return p},
    close(){closed=true;input.close();child.stderr.resume()}
  };
}
