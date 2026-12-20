export type LogEntry={id:string;level:'info'|'warn'|'error';message:string;createdAt:number;runId?:string};export type Usage={tokens:number;durationMs:number;cost:number};
export function appendLog(logs:LogEntry[],entry:Omit<LogEntry,'id'>):LogEntry[]{return [...logs,{...entry,id:`${entry.createdAt}:${logs.length}`}];}
export function summarizeUsage(values:Usage[]):Usage{return values.reduce((a,v)=>({tokens:a.tokens+v.tokens,durationMs:a.durationMs+v.durationMs,cost:a.cost+v.cost}),{tokens:0,durationMs:0,cost:0});}
export function redact(message:string):string{return message.replace(/(token|password|secret|key)=([^\s]+)/gi,'$1=[REDACTED]');}
export function filterLogs(logs:LogEntry[],level?:LogEntry['level']):LogEntry[]{return level?logs.filter(l=>l.level===level):[...logs];}
