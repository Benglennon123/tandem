#!/usr/bin/env python3
"""Where tandem dev agents spend tokens.

Scans Claude Code transcripts for this repo (every ~/.claude/projects dir whose
name contains "tandem") from the last N days (default 14) and prints the cost
split, the costliest sessions, tool result sizes and read habits.
Costs are input-equivalent weights, not dollars: cache read 0.1, 1 h cache
write 2, output 5.

Usage: python3 scripts/dev/token-audit.py [days]
"""
import os,glob,time,json,re,sys,collections as C
base=os.path.expanduser('~/.claude/projects')
DAYS=int(sys.argv[1]) if len(sys.argv)>1 else 14
cut=time.time()-DAYS*86400
files=[f for d in os.listdir(base) if 'tandem' in d for f in glob.glob(os.path.join(base,d,'*.jsonl'))+glob.glob(os.path.join(base,d,'*','subagents','*.jsonl')) if os.path.getmtime(f)>cut]
W=dict(inp=1,cw=2,cr=0.1,out=5)  # input-equivalent weights (1h cache writes)
tot=C.Counter(); bymodel=C.Counter()
tool_n=C.Counter(); tool_bytes=C.Counter()
bash_n=C.Counter(); bash_bytes=C.Counter()
read_whole=read_ranged=0; read_bytes_whole=read_bytes_ranged=0
reread=0; read_files=C.Counter(); reread_bytes=0
sess=[]; first_cw=[]; compactions=0; turns_all=[]
mcp_bytes=C.Counter()
cd_prefix=0; bash_total=0
grep_root=0
def key(cmd):
    c=cmd.strip()
    c=re.sub(r'^(cd [^&;]+(&&|;)\s*)+','',c)
    m=re.match(r'(just \S+|cargo \S+|git \S+|gh \S+|python3? \S+|scripts/\S+|\S+)',c)
    return m.group(1) if m else c[:20]
for f in files:
    pend={}; seen=set(); st=C.Counter(); turns=0; firstdone=False
    for line in open(f,errors='ignore'):
        try: e=json.loads(line)
        except: continue
        if e.get('type')=='system' and 'compact' in str(e.get('subtype','')): compactions+=1
        if e.get('isCompactSummary'): compactions+=1
        m=e.get('message') or {}
        if e.get('type')=='assistant':
            u=m.get('usage') or {}
            if u:
                turns+=1
                d=dict(inp=u.get('input_tokens',0),cw=u.get('cache_creation_input_tokens',0),cr=u.get('cache_read_input_tokens',0),out=u.get('output_tokens',0))
                if not firstdone: first_cw.append(d['cw']+d['cr']); firstdone=True
                for k,v in d.items(): st[k]+=v
                bymodel[m.get('model','?')]+=sum(W[k]*v for k,v in d.items())
            for c in m.get('content') or []:
                if isinstance(c,dict) and c.get('type')=='tool_use':
                    n=c['name']; i=c.get('input',{}); tool_n[n]+=1
                    info=(n,i)
                    pend[c['id']]=info
                    if n=='Bash':
                        bash_total+=1
                        if re.match(r'\s*cd ',i.get('command','')): cd_prefix+=1
                        bash_n[key(i.get('command',''))]+=1
                    if n=='Grep' and not i.get('path'): grep_root+=1
        elif e.get('type')=='user':
            cont=m.get('content')
            if isinstance(cont,list):
                for c in cont:
                    if isinstance(c,dict) and c.get('type')=='tool_result':
                        r=c.get('content'); s=len(json.dumps(r)) if not isinstance(r,str) else len(r)
                        info=pend.get(c.get('tool_use_id'))
                        if not info: continue
                        n,i=info; tool_bytes[n]+=s
                        if n=='Bash': bash_bytes[key(i.get('command',''))]+=s
                        if n.startswith('mcp__'): mcp_bytes[n]+=s
                        if n=='Read':
                            p=i.get('file_path','')
                            if i.get('offset') or i.get('limit'): read_ranged+=1; read_bytes_ranged+=s
                            else: read_whole+=1; read_bytes_whole+=s
                            k=(p,i.get('offset'),i.get('limit'))
                            if k in seen: reread+=1; reread_bytes+=s
                            seen.add(k); read_files[os.path.relpath(p,'/') .split('t3-',1)[-1].split('/',1)[-1] if '/worktrees/' in p else p]+=s
    for k,v in st.items(): tot[k]+=v
    turns_all.append(turns)
    sess.append((sum(W[k]*v for k,v in st.items()),turns,st['cw'],f))
cost=sum(W[k]*v for k,v in tot.items())
print('sessions',len(files),'turns',sum(turns_all),'compactions',compactions)
print('tokens M:',{k:round(v/1e6,1) for k,v in tot.items()})
print('cost share:',{k:f"{W[k]*v/cost:.0%}" for k,v in tot.items()})
print('by model:',{k:f"{v/cost:.0%}" for k,v in bymodel.most_common(5)})
sess.sort(reverse=True)
top=sum(s[0] for s in sess[:20])
print('top20 sessions share',f"{top/cost:.0%}")
for s in sess[:8]: print(f"  {s[0]/cost:.1%} turns={s[1]} {os.path.basename(os.path.dirname(s[3]))[-40:]}")
import statistics
print('turns/session median',statistics.median(turns_all),'p90',sorted(turns_all)[int(len(turns_all)*.9)])
print('first-turn context median',statistics.median(first_cw))
tb=sum(tool_bytes.values())
print('\nTOOL RESULT BYTES (MB, share, calls, avg KB)')
for n,b in tool_bytes.most_common(14): print(f"  {n:45} {b/2**20:6.1f} {b/tb:4.0%} {tool_n[n]:6} {b/max(tool_n[n],1)/1024:6.1f}")
print('\nBASH by command (MB, calls, avg KB)')
for n,b in bash_bytes.most_common(25): print(f"  {n:40} {b/2**20:6.2f} {bash_n[n]:5} {b/bash_n[n]/1024:6.1f}")
print('\nbash with cd prefix',cd_prefix,'/',bash_total,' grep w/o path',grep_root)
print('Read whole',read_whole,f"{read_bytes_whole/2**20:.1f}MB",'ranged',read_ranged,f"{read_bytes_ranged/2**20:.1f}MB",'exact rereads',reread,f"{reread_bytes/2**20:.1f}MB")
print('\nTOP READ FILES (MB)')
for p,b in read_files.most_common(20): print(f"  {b/2**20:5.2f} {p[-80:]}")
