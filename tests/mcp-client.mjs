import {Client} from '@modelcontextprotocol/sdk/client/index.js';
import {StdioClientTransport} from '@modelcontextprotocol/sdk/client/stdio.js';
import assert from 'node:assert/strict';
import path from 'node:path';
const p=path.resolve(process.argv[2]||'target/release/litedisplay.exe');
const c=new Client({name:'independent-client',version:'1.0'});
const t=new StdioClientTransport({command:p,args:['mcp','--demo']});
await c.connect(t);
try{
 const {tools}=await c.listTools();assert.equal(tools.length,8);
 console.log(c.getServerVersion(),tools.map(x=>x.name));
 const call=async(name,args={})=>{
  const r=await c.callTool({name,arguments:args});assert.equal(r.isError,false,JSON.stringify(r.content[0]));return r;
 };
 await c.ping();
 const {lease_id}= (await call('display_create',{mode:'1280x720'})).structuredContent;
 const check=await call('display_capture',{lease_id,max_side:256});
 assert.equal(check.content[1].type,'image');assert.equal(Buffer.from(check.content[1].data,'base64').readUInt32BE(16),256);
 assert.equal((await call('display_status',{lease_id,since:check.structuredContent.revision})).structuredContent.valid,true);
 assert.equal((await call('display_wait',{lease_id,condition:'stable',quiet_ms:30})).structuredContent.outcome,'stable');
 await call('display_resize',{lease_id,mode:'1920x1080'});
 await call('display_release',{lease_id});
 assert.equal((await call('display_list')).structuredContent.leases.length,0);
 await call('display_diagnose');
 console.log('Official SDK round trip OK')
}finally{await c.close()}
