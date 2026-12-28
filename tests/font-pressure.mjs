import {readFile} from 'node:fs/promises';
import {performance} from 'node:perf_hooks';
import assert from 'node:assert/strict';

// 将每轮分配限制在单一字体。页端检查写入顺序和有效编号，迟到块不得复活取消任务。
function prepareFont(bytes){
  const state={data:null,next:0,face:null};
  let maxDecodeMs=0;
  const long=[];
  const collect=items=>{for(const entry of items)long.push(entry.duration)};
  const observer=new PerformanceObserver(list=>collect(list.getEntries()));
  observer.observe({type:'longtask'});
  return {
    stop(){
      collect(observer.takeRecords());
      observer.disconnect();
      return {count:long.length,maxMs:Math.max(0,...long)};
    },
    begin(id){
      state.data=new Uint8Array(bytes);state.next=0;state.id=id;
      maxDecodeMs=0;
    },
    write(id,offset,block){
      if(state.id!==id||!state.data||offset!==state.next)return false;
      const start=performance.now();
      const raw=Uint8Array.fromBase64?Uint8Array.fromBase64(block):Uint8Array.from(atob(block),c=>c.charCodeAt(0));
      if(raw.length>bytes-offset)return false;
      state.data.set(raw,offset);
      maxDecodeMs=Math.max(maxDecodeMs,performance.now()-start);
      state.next+=raw.length;
      return true;
    },
    decodeTime:()=>maxDecodeMs,
    async finish(id){
      if(state.id!==id||state.next!==bytes)return false;
      const face=new FontFace('StageZeroPressure',state.data);
      await face.load();
      if(state.id!==id)return false;
      document.fonts.add(face);state.face=face;
      return document.fonts.has(face);
    },
    cancel(){
      if(state.face)document.fonts.delete(state.face);
      state.data=state.face=state.id=null;
      return state.next;
    }
  };
}

function stats(values){
  const sorted=values.toSorted((a,b)=>a-b);
  const ms=x=>Number(x.toFixed(2));
  return {n:sorted.length,p95:ms(sorted[Math.ceil(sorted.length*0.95)-1]),max:ms(sorted.at(-1))};
}

// 记录同一扁平会话上的写入等待与控制消息延迟，包含编码和浏览器解码，不代替 Rust 服务实测。
async function transfer(session,root,bytes,size,credit){
  const {evaluate,send}=session;
  const block=size||bytes.length;
  const control=[],encode=[],write=[];
  let heap=0,buffers=0,rss=0;
  async function sample(){
    const p=await send('Runtime.getHeapUsage');
    heap=Math.max(heap,p.usedSize);
    buffers=Math.max(buffers,p.backingStorageSize??0);
    rss=Math.max(rss,process.memoryUsage().rss);
  }
  const job=root+'.job';
  // 两种字体的混排总宽可能巧合相同，分别比较窄字、宽字、中文和同一段字形的像素。
  const rendering=()=>evaluate(`(()=>{
    const ctx=document.createElement('canvas').getContext('2d');
    ctx.font='26px StageZeroPressure, Arial, sans-serif';
    ctx.fillText('更纱 Wi 123',0,30);
    const pixels=ctx.getImageData(0,0,230,40).data;
    let checksum=0;
    for(let i=3;i<pixels.length;i+=4)checksum=(Math.imul(checksum,31)+pixels[i])>>>0;
    return {checksum,widths:['iiiiiiii','WWWWWWWW','中文、界面与代码','Wi0123456'].map(t=>ctx.measureText(t).width)};
  })()`,false);
  const before=await rendering();
  await evaluate(`void (${job}=(${prepareFont})(${bytes.length}))`);
  try{
    await evaluate(`${job}.begin(1)`);
    const part=bytes.subarray(0,Math.min(block,65536)).toString('base64');
    assert.equal(await evaluate(`${job}.write(1,0,"${part}")`),true);
    await evaluate(`${job}.cancel();${job}.begin(2)`);
    assert.equal(await evaluate(`${job}.write(1,0,"${part}")`),false);
    const start=performance.now();
    for(let offset=0;offset<bytes.length;){
      const flight=[];
      const t=performance.now();
      for(let slot=0;slot<credit&&offset<bytes.length;slot++){
        const now=performance.now();
        const chunk=bytes.subarray(offset,offset+block);
        const base64=chunk.toString('base64');
        encode.push(performance.now()-now);
        const before=performance.now();
        flight.push(evaluate(`${job}.write(2,${offset},"${base64}")`));
        write.push(performance.now()-before);
        offset+=chunk.length;
      }
      // 从开始编码计时，模拟续期与一次颜色切换，测量整批在途分块造成的等待。
      flight.push(evaluate(`(()=>{
        const state=${root};state.renewed=performance.now();
        state.sheet.replaceSync(':root{--theme-stage-zero:ready;--probe-color:${offset}}');
        return getComputedStyle(document.documentElement).getPropertyValue('--probe-color').trim()==='${offset}';
      })()`).then(ok=>{
        control.push(performance.now()-t);return ok;
      }));
      assert.ok((await Promise.all(flight)).every(Boolean),'分块或控制应答异常');
      if(offset>=bytes.length||offset%(8*1024*1024)===0)await sample();
    }
    const load=performance.now();
    assert.equal(await evaluate(`${job}.finish(2)`),true);
    const end=performance.now();
    const loaded=await rendering();
    assert.notEqual(loaded.checksum,before.checksum,'默认世界未使用已加载字体');
    assert.notDeepEqual(loaded.widths,before.widths,'所有测试文本尺寸相同');
    await sample();
    const longTasks=await evaluate(`${job}.stop()`);
    const decodeMax=await evaluate(`${job}.decodeTime()`);
    assert.equal(await evaluate(`${job}.cancel()`),bytes.length);
    assert.deepEqual(await rendering(),before,'移除字体后未恢复');
    return {size,credit,elapsed:Math.round(end-start),load:Math.round(end-load),control:stats(control),
      encode:stats(encode),write:stats(write),decodeMax,longTasks,heap,buffers,rss};
  }finally{await evaluate(`${job}.stop();${job}.cancel();delete ${job}`)}
}

/** 用随包更纱字体对照整体投递、两档块大小和两个在途额度。 */
export async function checkFontPressure(session,key){
  const results=[];
  for(const name of ['SarasaUiSC-Regular','SarasaMonoSlabSC-Regular']){
    const bytes=await readFile(new URL('../assets/fonts/'+name+'.ttf',import.meta.url));
    for(const [size,credit] of [[0,1],[256,1],[512,1],[256,2],[512,2]]){
      const row=await transfer(session,'window['+key+']',bytes,size*1024,credit);
      results.push({name,...row});
      console.log('字体压力',name,size,credit,'控制等待 P95 / 最大值',row.control.p95,row.control.max,'总耗时',row.elapsed);
    }
  }
  return results;
}
