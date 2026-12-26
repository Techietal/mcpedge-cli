"""Wire-level tests for modern and legacy discovery, header mirroring and page integrity."""
import http.server
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import threading

exe=Path(sys.argv[1]).resolve()
modern='2026-07-28'
legacy='2025-11-25'
count=0


def run(code,*args):
    global count
    p=subprocess.run([exe,*args,'--json'],text=True,capture_output=True,timeout=25)
    assert p.returncode==code,(args,p.stdout,p.stderr)
    assert 'CANARY' not in p.stdout+p.stderr
    count+=1
    return json.loads(p.stdout)


class Server(http.server.BaseHTTPRequestHandler):
    def log_message(self,*args):
        pass

    def do_POST(self):
        p=json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        m=p['method']
        self.server.events.append(m)
        case=self.path[1:]
        version=legacy if case in ('legacy','old') else modern
        if case=='old':
            version='2025-06-18'
        h=self.headers
        stateful=version!=modern and m!='server/discover'
        if not stateful:
            meta=p['params']['_meta']
            assert meta['io.modelcontextprotocol/protocolVersion']==h['MCP-Protocol-Version']==modern
            assert h['Mcp-Method']==m and not h.get('Mcp-Session-Id')
            assert meta['io.modelcontextprotocol/clientCapabilities']=={}
            assert meta['io.modelcontextprotocol/clientInfo']['name']=='mcpedge'
        elif m!='initialize':
            assert h['Mcp-Session-Id']=='CANARY-session' and h['MCP-Protocol-Version']==version
        if m=='notifications/initialized':
            assert stateful
            self.send_response(202)
            self.end_headers()
            return
        packet=dict(jsonrpc='2.0',id=p['id'])
        code=200
        if m=='server/discover':
            if case in ('legacy','old','unsupported','mismatch','auth'):
                code=401 if case=='auth' else 400
                packet['error']=dict(code={'legacy':-32000,'mismatch':-32020}.get(case,-32022),
                                     data={'supported':[version] if case=='old' else []},message='CANARY')
            else:
                packet['result']=dict(supportedVersions=[modern],capabilities={'tools':{}},
                                      ttlMs=0,cacheScope='private',_meta={'io.modelcontextprotocol/serverInfo':{'name':'lab','version':'1'}})
        elif m=='initialize':
            assert stateful and p['params']['protocolVersion']==version
            packet['result']=dict(protocolVersion=version,capabilities={'tools':{}},serverInfo=dict(name='lab',version='1'))
        elif m=='tools/list':
            cursor=p['params'].get('cursor')
            i=[None,'','CANARY+/='].index(cursor)
            schema=dict(type='object',properties={'region':{'type':'string','x-mcp-header':'location'}})
            if case=='invalid' and i==2:
                schema['properties']['region']['x-mcp-header']='bad\nheader'
            name=['first','second','last'][i]
            if i==2 and case=='duplicate':
                name='first'
            result=dict(tools=[dict(name=name,inputSchema=schema)],ttlMs=0,cacheScope='private')
            if i<2:
                result['nextCursor']=['','CANARY+/='][i]
            if case=='loop' and i==2:
                result['nextCursor']=''
            if case=='malformed':
                result['nextCursor']=123
            if case=='truncated' and i==2:
                code=500
            packet['result']=result
        else:
            assert m=='tools/call' and p['params']['name']=='last'
            if not stateful:
                assert h['Mcp-Name']=='last'
                if 'region' in p['params']['arguments']:
                    assert h['Mcp-Param-location']=='=?base64?w6k=?='
            packet['result']=dict(content=[dict(type='text',text='ok')])
        self.send_response(code)
        if m in ('initialize','server/discover'):
            self.send_header('Mcp-Session-Id','CANARY-session')
        self.send_header('Content-Type','application/json')
        self.end_headers()
        self.wfile.write(json.dumps(packet).encode())


with tempfile.TemporaryDirectory() as td, http.server.ThreadingHTTPServer(('127.0.0.1',0),Server) as s:
    root=Path(td)
    s.events=[]
    threading.Thread(target=s.serve_forever,daemon=True).start()
    base=f'http://127.0.0.1:{s.server_port}/'
    for case,v in [('modern',modern),('legacy',legacy),('old','2025-06-18')]:
        s.events.clear()
        result=run(0,'inventory','--direct',base+case)
        assert result['pages']==3 and result['tools']==['first','last','second'] and result['protocol']==v
        assert s.events==['server/discover']+([] if v==modern else ['initialize','notifications/initialized'])+['tools/list']*3
    for case in ['auth','unsupported','mismatch','malformed','loop','duplicate','truncated']:
        s.events.clear()
        run(2,'inventory','--direct',base+case)
        assert 'initialize' not in s.events
    run(2,'inventory','--direct',base+'legacy','--protocol','modern')
    run(0,'inventory','--direct',base+'legacy','--protocol','legacy')
    result=run(0,'inventory','--direct',base+'invalid')
    assert result['excluded']==1 and 'last' not in result['tools']
    args=root/'args.json'
    args.write_text(json.dumps(dict(region='é')))
    flags=['compare','--direct',base+'modern','--remote',base+'modern']
    mixed=run(0,*flags[:-1],base+'legacy','--call','last','--args-file',args)
    assert mixed['protocols']==[modern,legacy] and mixed['negotiation_comparable'] is False
    run(2,*flags[:-1],base+'legacy','--runs','5')
    run(0,*flags,'--call','last','--args-file',args)
    v=run(0,*flags,'--runs','5','--slow-ms','1000')
    assert [t['stage'] for t in v['stages']]==['server/discover','tools/list']
    saved=root/'modern.json'
    saved.write_text(json.dumps(v))
    q=run(0,'latency',saved,'--slow-ms','1000'); assert q['stages']==v['stages'],(q['stages'],v['stages'])
    run(2,*flags,'--runs','5','--notify-ms','20')
    run(2,*flags[:-1],base+'modern','--runs','5','--call','last','--latency-baseline',saved)
    doc=run(0,'snapshot','--direct',base+'modern')
    assert doc['minimum_tools']==3 and 'last' in doc['required_tools']
    saved.write_text(json.dumps(doc))
    run(0,'check','--direct',base+'legacy','--baseline',saved)
    pages=[dict(result=dict(tools=[],nextCursor='')),dict(cursor='',result=dict(tools=[dict(name='last')]))]
    for seq,status in [(pages,0),([dict(pages[0],error={}),pages[1]],2),(pages[:1],2),(pages[::-1],2),(pages+[pages[1]],2)]:
        saved.write_text(json.dumps(dict(pages=seq)))
        run(status,'snapshot',saved)
    s.shutdown()
print(count,'protocol checks passed')
