// Tiny viewer for the .dc.html design files. For looking only: the app does not use it.
window.DCLogic=class extends React.Component{};
const cache={};const ren={class:'className',for:'htmlFor'};
const camel=s=>s.replace(/-([a-z])/g,(_,c)=>c.toUpperCase());
function look(p,sc){p=p.trim();if(p==='true')return true;if(p==='false')return false;if(/^-?[\d.]+$/.test(p))return +p;let v=sc;for(const k of p.split('.'))v=v==null?undefined:v[k];if(v===undefined)(window.MISS=window.MISS||new Set()).add(p);return v}
function val(s,sc){const m=s.match(/^\{\{([^}]*)\}\}$/);if(m)return look(m[1],sc);return s.replace(/\{\{([^}]*)\}\}/g,(_,p)=>look(p,sc))}
const FIX={onclick:'onClick',onchange:'onChange',onsubmit:'onSubmit',onpointerdown:'onPointerDown',onpointermove:'onPointerMove',onpointerup:'onPointerUp',readonly:'readOnly',autocomplete:'autoComplete'};
function sty(s){const o={};s.split(';').forEach(d=>{const i=d.indexOf(':');if(i<0)return;o[camel(d.slice(0,i).trim())]=d.slice(i+1).trim()});return o}
function R(n,sc,key){if(n.nodeType===3){const t=val(n.data,sc);return t===true||t===false?null:t}if(n.nodeType!==1)return null;const t=n.tagName.toLowerCase();
const kids=(s2)=>[...n.childNodes].map((c,i)=>R(c,s2||sc,i));
if(t==='helmet')return null;if(t==='sc-if')return val(n.getAttribute('value'),sc)?React.createElement(React.Fragment,{key},...kids()):null;
if(t==='sc-for')return React.createElement(React.Fragment,{key},...(val(n.getAttribute('list'),sc)||[]).map((it,i)=>React.createElement(React.Fragment,{key:i},...kids({...sc,[n.getAttribute('as')]:it,$index:i}))));
const a={key};for(const at of n.attributes){if(at.name.startsWith('hint-'))continue;let v=val(at.value,sc);let k=at.name;if(t==='dc-import'){a[camel(k)]=v;continue}
if(k==='style')v=sty(v);k=FIX[k]||ren[k]||(/^(aria|data)-/.test(k)?k:camel(k));a[k]=v}
if(t==='dc-import'){return React.createElement(cache[a.name],a)}
const name=n.namespaceURI.includes('svg')?n.tagName:t;const k=kids();return React.createElement(name,a,...k)}
async function load(name){if(cache[name])return;const h=await(await fetch('project/'+name+'.dc.html')).text();const src=h.match(/data-dc-script[^]*?>\n([^]*?)<\/script>/)[1];const body=h.match(/<x-dc>([^]*?)<\/x-dc>/)[1];
const d=document.createElement('template');d.innerHTML=body.replace(/<helmet>[^]*?<\/helmet>/,(m)=>{const s=m.match(/<style>[^]*?<\/style>/);if(s)document.head.insertAdjacentHTML('beforeend',s[0]);return ''});
const C=new Function('DCLogic',src+';return Component')(DCLogic);cache[name]=class extends C{render(){const v=this.renderVals();return React.createElement(React.Fragment,null,...[...d.content.childNodes].map((c,i)=>R(c,v,i)))}};
for(const m of body.matchAll(/dc-import name="(\w+)"/g))await load(m[1])}
(async()=>{const n=new URLSearchParams(location.search).get('f');await load(n);ReactDOM.createRoot(document.getElementById('r')).render(React.createElement(cache[n],{}));window.READY=1})();
