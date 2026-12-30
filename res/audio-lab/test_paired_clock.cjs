// Run "node --test res/audio-lab/test_paired_clock.cjs" without any packages.
// Build codec.rs and opt in with FIELD_CODEC=1 to test the project's Opus build.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const {spawnSync} = require('node:child_process');
const html = fs.readFileSync(path.join(__dirname, 'paired-clock.html'), 'utf8');
const script = /<script id="measure">([\s\S]+?)<\/script>/.exec(html)[1];
const {analyze, measure, unpack, makeSignal, patterns, summarize, levelSeries, levelExample} =
  vm.runInNewContext(script + '\n;({analyze,measure,unpack,makeSignal,patterns,summarize,levelSeries,levelExample})',
                     {Float32Array, Uint8Array, ArrayBuffer, DataView, Math, Number});
const rate = 48000;
const close = (actual, expected, tol=0.001) => {
  assert.ok(Number.isFinite(actual) && Math.abs(actual-expected)<=tol, [actual, expected].join(' vs '));
};
function stamp(data, id, position, scale=1) {
  const burst = patterns[id-1].full.data;
  for (let i=0; i<burst.length; i++) data[position+i] += scale*burst[i];
}
function channel(seconds=25) {
  return new Float32Array(rate*seconds);
}

test('offline demo has a known gap and long tail, no recording API or network', () => {
  assert.match(html, /default-src 'none'/);
  assert.match(html, /connect-src 'none'/);
  assert.doesNotMatch(html, /getUserMedia|fetch\(|XMLHttpRequest|localStorage|WebSocket|<script\s+src/i);
  const {stats, rows} = analyze(makeSignal(true));
  assert.equal(rows[9].state, '未檢出');
  assert.equal(rows[10].delay, 96);
  assert.equal(stats.count, 23);
  assert.equal(stats.p50, 90);
  assert.equal(stats.p95, 164);
  assert.equal(stats.max, 188);
  close(stats.gain, -6.02, .01);
  close(stats.drift, 0, .01);
  assert.throws(() => unpack(makeSignal()), /雙聲道/);
});

test('exclude shared signal, reversed, missing, echoes and out-of-range bursts', () => {
  const a=channel(9), b=channel(9);
  for(let i=1; i<=8; i++) {
    const p=(i-.5)*rate;
    if(i!==5) stamp(a,i,p);
    if(i!==6) stamp(b,i,p+[0,0,-4800,38500,3800,4900,0,6100,38400][i]);
    if(i===4) stamp(b,i,p+8300);
    if(i===7) stamp(a,i,p+7000);
  }
  const rows=measure(a,b), stats=summarize(rows);
  assert.deepEqual(Array.from(rows.slice(0,8), x=>x.state),
    ['兩軌重疊','右聲道較早','超過範圍','多重回音','缺少參考','未檢出','參考重複','已配對']);
  assert.equal(stats.count, 1);
  assert.equal(stats.p95, 800);
  assert.equal(stats.drift,null);
  assert.equal(summarize(measure(channel(2),channel(2))).p50,null);
});

test('detect polarity reversal, known loss of gain and a delay trend in additive noise', () => {
  const a=channel(), b=channel();
  let state=54;
  for (let i=0; i<b.length; i++) {
    state=(Math.imul(state,1664525)+1013904223)>>>0;
    b[i]=(state/4294967296-.5)*.004;
  }
  for (let i=0; i<24; i++) {
    const p=(i+.38)*rate;
    stamp(a,i+1,Math.round(p));
    stamp(b,i+1,Math.round(p)+i*48+4800,i<12?-.8:-.4);
  }
  const result=summarize(measure(a,b));
  assert.equal(result.count,24);
  close(result.p50,111,.05);
  close(result.p95,122,.05);
  close(result.drift,-6.0206,.05);
});

// One marker in a one-second sample, including a padded unknown chunk.
function stereo(hz,bits,encoding,ext=false) {
  const step=bits/4, fmt=ext?40:16, off=38+fmt;
  const data=new ArrayBuffer(off+hz*step), d=new DataView(data);
  const text=(p,s)=>new Uint8Array(data,p,s.length).set(Buffer.from(s));
  const u16=(p,n)=>d.setUint16(p,n,true), u32=(p,n)=>d.setUint32(p,n,true);
  text(0,'RIFF'); u32(4,data.byteLength-8); text(8,'WAVEfmt '); u32(16,fmt);
  u16(20,ext?65534:encoding); u16(22,2); u32(24,hz); u32(28,hz*step);
  u16(32,step); u16(34,bits);
  if(ext) {
    u16(36,22); u16(38,bits); u32(40,3); u32(44,encoding);
    u32(48,0x00100000); u32(52,0xaa000080); u32(56,0x719b3800);
  }
  text(20+fmt,'JUNK'); u32(24+fmt,1);
  text(30+fmt,'data'); u32(34+fmt,hz*step);
  const ref=patterns[0].full.data;
  for(let i=0; i<Math.floor(ref.length*hz/rate); i++) {
    const v=ref[Math.round(i*rate/hz)] || 0;
    for(let c=0; c<2; c++) {
      const pos=off+step*((1+c)*hz/10+i)+c*step/2;
      if(encoding===3) d.setFloat32(pos,v,true);
      else {
        const s=Math.round(v*2**(bits-1));
        for(let j=0; j<bits/8; j++) d.setUint8(pos+j,s>>(8*j));
      }
    }
  }
  return data;
}

test('PCM 16/24/32, IEEE float, extensible WAV, 44.1/48/96 kHz', () => {
  for(const hz of [44100,48000,96000]) {
    for(const [bits,type,ext] of [[16,1],[24,1,true],[32,1],[32,3],[32,3,true]]) {
      const {stats}=analyze(stereo(hz,bits,type,ext));
      assert.equal(stats.count,1);
      close(stats.p50,100,.05);
      close(stats.gain,0,.005);
    }
  }
});

test('reject malformed inputs, invalid block sizes, unknown subtypes and NaNs', () => {
  const invalid=stereo(48000,32,3);
  new DataView(invalid).setFloat32(54,NaN,true);
  assert.throws(()=>unpack(invalid),/浮點數/);
  for(const [offset,value] of [[32,22],[44,0x10001],[50,5],[36,65535],[28,1000],[74,0x12345678]]) {
    const data=stereo(48000,24,1,true);
    new DataView(data).setUint32(offset,value,true);
    assert.throws(()=>unpack(data));
  }
  assert.throws(()=>unpack(stereo(48000,16,1).slice(0,90)));
  assert.throws(()=>unpack(stereo(32000,16,1)),/kHz/);
  assert.throws(()=>unpack(new ArrayBuffer(0)));
});

test('receiver alone reports levels, with no latency and no invented measurements', () => {
  const demo=levelExample();
  assert.equal(demo.count,23);
  assert.equal(demo.rows[9].gain,null);
  assert.equal(demo.rows[9].state,'未檢出');
  assert.ok(demo.rows.every(row=>!('delay' in row)));
  close(demo.drift,20*Math.log10(.5));
  const {left,channels,right}=unpack(makeSignal(),true);
  assert.equal(channels,1);
  assert.equal(right,null);
  const mono=levelSeries(left);
  assert.equal(mono.count,24);
  close(mono.gain,0,.01);
  close(mono.drift,0,.01);
  assert.equal(levelSeries(unpack(makeSignal(true),true).left).count,24);
  for(const sampleRate of [16000,22050,24000,32000]){
    const {left}=unpack(stereo(sampleRate,16,1),true);
    assert.equal(levelSeries(left).count,1);
  }
});

test('receiver ignores repeated bursts and suppresses sparse or silent gain changes', () => {
  const signal=channel();
  assert.equal(levelSeries(signal).gain,null);
  assert.equal(levelSeries(signal).drift,null);
  for(let i=1;i<=21;i++)stamp(signal,i,i*rate,.25);
  stamp(signal,8,rate/2,.5);
  const q=levelSeries(signal);
  assert.equal(q.count,20);
  assert.equal(q.rows[7].state,'重複');
  assert.equal(q.drift,null);
  close(q.gain,20*Math.log10(.25));
  const invalid=makeSignal(),view=new DataView(invalid);
  view.setUint16(22,3,true);
  assert.throws(()=>unpack(invalid,true),/單聲道/);
});

for(const frame of [240,480]) {
  test('real magnum-opus 96 kb/s, '+frame+' samples, 100 ms reference path', {
    skip:process.env.FIELD_CODEC !== '1'
  }, t=>{
    const pcm=new Int16Array(makeSignal(),44);
    const a=Float32Array.from(pcm,x=>x/32768);
    const file=path.join(__dirname,'../../target/audio-lab/codec',
                         process.platform==='win32'?'codec.exe':'codec');
    const result=spawnSync(file,[String(frame),'96000'],{
      input:Buffer.from(a.buffer),maxBuffer:8*1024*1024,windowsHide:true,timeout:30000
    });
    assert.ifError(result.error);
    assert.equal(result.status,0);
    assert.equal(result.stdout.length,a.byteLength);
    const [lookahead,packets]=result.stderr.toString().trim().split(/\s+/).map(Number);
    assert.equal(packets*frame,a.length);
    const b=channel();
    for(let i=0; i<b.length-4800; i++) b[i+4800]=result.stdout.readFloatLE(i*4)*.5;
    const levels=levelSeries(b);
    assert.equal(levels.count,24);
    close(levels.gain,-6.02,1);
    close(levels.drift,0,.7);
    const rows=measure(a,b), stats=summarize(rows);
    t.diagnostic(JSON.stringify({frame,lookahead,packets,...stats}));
    assert.equal(stats.count,24);
    for(const row of rows) close(row.delay,100+lookahead*1000/rate,.15);
    close(stats.gain,-6.02,1);
    close(stats.drift,0,.7);
  });
}
