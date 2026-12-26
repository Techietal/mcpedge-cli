"""Loopback-only MCP subset and forwarding gateway with deterministic test mutations."""
import contextlib, http.client, http.server, json, threading, time

AUTH=['challenge-lost','redirect','prm-html','prm-404','wrong-resource','issuer-mismatch','no-pkce','as-html']
AC=['auth-normal','auth-extra','auth-root']
RPC=['login-page','forbidden','missing-tool','required-input','text-missing','opaque-text','object-missing','value-change','error-flag','coalesced','slow-route','list-timeout-status']
RC=['normal','reorder','formatting','extra-meta','stream','slow-both','text-only']
ALL=AUTH+AC+RPC+RC+['modern','pulse','batch','partial','late-completion']
PRM='/.well-known/oauth-protected-resource/mcp'
AS='/.well-known/oauth-authorization-server'
V='2025-11-25'
def enc(x):return json.dumps(x,separators=(',',':')).encode()
def js(x,status=200,**headers):return status,'application/json',enc(x),headers
def html(status=200,**headers):return status,'text/html',b'<html><title>Sign in</title></html>',headers

def origin(case,path,method,p,base):
    if case in AUTH+AC:
        prm=PRM.removesuffix('/mcp') if case=='auth-root' else PRM
        if path=='/mcp':
            return js({'error':'unauthorized'},401,**{'WWW-Authenticate':f'Bearer resource_metadata="{base}{prm}"'})
        if path==prm:return js(dict(resource=base+'/mcp',authorization_servers=[base],bearer_methods_supported=['header']))
        if path==AS:
            return js(dict(issuer=base,authorization_endpoint=base+'/authorize',token_endpoint=base+'/token',
                registration_endpoint=base+'/register',code_challenge_methods_supported=['S256'],
                grant_types_supported=['authorization_code','refresh_token'],response_types_supported=['code'],
                token_endpoint_auth_methods_supported=['none'],authorization_response_iss_parameter_supported=True))
        if path=='/token':return js({'error':'invalid_grant'},400)
        return js({},404)
    if path!='/mcp':return js({},404)
    if method!='POST':return js({},405,Allow='POST')
    m=p.get('method')
    if m and m.startswith('notifications/'):return 202,'application/json',b'',{}
    def reply(r):return js({'jsonrpc':'2.0','id':p.get('id'),'result':r})
    if case=='modern':
        meta=p.get('params',{}).get('_meta',{})
        assert meta['io.modelcontextprotocol/protocolVersion']=='2026-07-28'
        assert meta['io.modelcontextprotocol/clientInfo']['name']=='mcpedge'
        assert meta['io.modelcontextprotocol/clientCapabilities']=={}
        assert m in ('server/discover','tools/list','tools/call')
        if m=='server/discover':
            return reply(dict(supportedVersions=['2026-07-28'], capabilities={'tools':{}},
                              _meta={'io.modelcontextprotocol/serverInfo':dict(name='bench',version='1.0')},
                              ttlMs=0,cacheScope='private'))
        if m=='tools/list':
            index=[None,'','next/+='].index(p['params'].get('cursor'))
            tool=dict(name=['first','extra','sample'][index],inputSchema=dict(type='object'))
            result=dict(tools=[tool],ttlMs=0,cacheScope='private')
            if index<2:result['nextCursor']=['','next/+='][index]
            return reply(result)
        case='pulse'
    if m=='initialize':return reply(dict(protocolVersion=V,capabilities={'tools':{}},serverInfo={'name':'bench','version':'1.0'}))
    if m=='ping':return reply({})
    if m=='tools/list':
        return reply({'tools':[dict(name=n,description='Return a synthetic sample without changing state.',inputSchema={'type':'object','properties':{}}) for n in ('sample','extra')]})
    if m=='tools/call' and p['params']['name']=='sample':
        r=dict(content=[dict(type='text',text='{"count":7}')],isError=False)
        if case!='text-only':r.update(structuredContent={'count':7})
        out=reply(r)
        if case in ('pulse','batch','partial'):
            token=p['params']['_meta']['progressToken']
            messages=[b'data: '+enc(dict(jsonrpc='2.0',method='notifications/progress',params=dict(progressToken=token,progress=n,total=3)))+b'\n\n' for n in (1,2,3)]
            return 200,'text/event-stream',messages+[b'data: '+out[2]+b'\n\n'],{}
        if case in ('coalesced','stream','slow-both','slow-route'):
            return 200,'text/event-stream',[b': heartbeat 1\n\n',b': heartbeat 2\n\n',b'event: message\ndata: '+out[2]+b'\n\n'],{}
        return out
    return js(dict(jsonrpc='2.0',id=p.get('id'),error=dict(code=-32601,message='Method not found')))

def mutate(case,path,m,status,mime,body,h,base):
    if path=='/mcp' and status==401:
        if case=='redirect':return html(302,Location=base+'/signin')
        if case=='challenge-lost':h.pop('WWW-Authenticate',None)
    if path==PRM:
        if case=='prm-html':return html()
        if case=='prm-404':return js({},404)
        d=json.loads(body)
        if case=='wrong-resource':d['resource']+='/'
        if case=='auth-extra':d['resource_name']='Lab'
        return js(d)
    if path==AS:
        if case=='as-html':return html()
        d=json.loads(body)
        if case=='issuer-mismatch':d['issuer']+='/wrong'
        if case=='no-pkce':d.pop('code_challenge_methods_supported')
        return js(d)
    if m=='initialize':
        if case=='login-page':return html()
        if case=='forbidden':return js(dict(error='denied'),403)
    if status==200 and mime=='application/json' and m in ('tools/list','tools/call'):
        d=json.loads(body);r=d['result']
        if m=='tools/list':
            if case=='list-timeout-status':return js(dict(error='gateway timeout'),504)
            if case=='missing-tool':r['tools'].pop()
            if case=='reorder':r['tools'].reverse()
            if case=='required-input':r['tools'][1]['inputSchema'].update(properties={'name':{'type':'string'}},required=['name'])
        else:
            if case=='text-missing':r['content']=[]
            if case=='opaque-text':r['content'][0]['text']='sample: completed.'
            if case=='object-missing':del r['structuredContent']
            if case=='value-change':r['structuredContent']['count']=8
            if case=='error-flag':r['isError']=True
            if case=='extra-meta':r['_meta']={'trace':'example'}
            if case=='formatting':r['content'][0]['text']='{ "count": 7 }'
        return js(d)
    return status,mime,body,h

class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self,*a):pass
    def begin(self,status,mime,h,size=None):
        self.send_response(status);self.send_header('Content-Type',mime)
        if size is not None:self.send_header('Content-Length',str(size))
        for k,v in h.items():self.send_header(k,v)
        self.end_headers()
    def handle_request(self):
        s=self.server;case=s.case
        raw=self.rfile.read(int(self.headers.get('Content-Length',0)))
        try:p=json.loads(raw)
        except ValueError:p={}
        base='http://'+self.headers['Host']
        if case=='modern':
            assert self.headers['Mcp-Method']==p['method']
            assert self.headers['MCP-Protocol-Version']=='2026-07-28'
            assert 'Mcp-Session-Id' not in self.headers
            if p['method']=='tools/call':assert self.headers['Mcp-Name']=='sample'
        if s.upstream is None:
            status,mime,body,h=origin(case,self.path,self.command,p,base)
            if isinstance(body,list):
                self.begin(status,mime,h)
                for i,part in enumerate(body):
                    if case in ('modern','pulse','batch','partial') and i==len(body)-1:
                        time.sleep(.5)
                    elif i or case=='slow-both':time.sleep(.13)
                    self.wfile.write(part);self.wfile.flush()
                return
        else:
            # Preserve the route's public authority for discovery documents.
            with contextlib.closing(http.client.HTTPConnection('127.0.0.1',s.upstream,timeout=4)) as cn:
                mirrors={k:v for k,v in self.headers.items() if k.lower().startswith('mcp-')}
                cn.request(self.command,self.path,raw,{**mirrors,'Host':self.headers['Host'],'Content-Type':self.headers.get('Content-Type','application/json')})
                r=cn.getresponse();mime=r.getheader('Content-Type');h={k:v for k,v in r.getheaders() if k in ['WWW-Authenticate','Location','Allow']}
                if mime=='text/event-stream':
                    self.begin(r.status,mime,h)
                    if case=='partial':
                        self.wfile.write(r.readline()+r.readline());self.wfile.flush()
                        self.wfile.write(r.read());return
                    if case in ('coalesced','batch'):self.wfile.write(r.read());return
                    if case=='slow-route':time.sleep(.32)
                    while line:=r.readline():
                        self.wfile.write(line);self.wfile.flush()
                    return
                if case=='late-completion' and p.get('method')=='tools/call':
                    time.sleep(.65)
                status,mime,body,h=mutate(case,self.path,p.get('method'),r.status,mime,r.read(),h,base)
        self.begin(status,mime,h,len(body));self.wfile.write(body)
    do_POST=do_GET=do_DELETE=handle_request
@contextlib.contextmanager
def pair(case):
    assert case in ALL
    with contextlib.ExitStack() as stack:
        ports=[]
        for _ in range(2):
            srv=stack.enter_context(http.server.ThreadingHTTPServer(('127.0.0.1',0),Handler))
            srv.case=case;srv.upstream=ports[0] if ports else None;ports.append(srv.server_port)
            threading.Thread(target=srv.serve_forever,args=(.02,),daemon=True).start()
            stack.callback(srv.shutdown)
        yield tuple('http://127.0.0.1:%s/mcp'%p for p in ports)
