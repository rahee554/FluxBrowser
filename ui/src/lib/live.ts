// Shaders of the live wallpapers (LiveWallpaper.svelte). t = seconds, r = size, m = pointer (0..1, y up), k = 1 while the pointer is over it.
export const VERT = "attribute vec2 p;void main(){gl_Position=vec4(p,0.,1.);}";
const HEAD = `precision highp float;uniform float t,k;uniform vec2 r,m;
float h(vec2 p){p=fract(p*vec2(123.34,456.21));p+=dot(p,p+45.32);return fract(p.x*p.y);}
float n(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(h(i),h(i+vec2(1,0)),f.x),mix(h(i+vec2(0,1)),h(i+1.),f.x),f.y);}
float fbm(vec2 p){float a=.5,s=0.;for(int i=0;i<4;i++){s+=a*n(p);p=p*2.03+7.1;a*=.5;}return s;}
vec3 fin(vec3 c,vec2 f){return c+(h(f+fract(t))-.5)/200.;}
`;
const main = (body: string) => `${HEAD}void main(){vec2 u=gl_FragCoord.xy/r,a=vec2(r.x/r.y,1.),q=u*a,w=m*a;float d=distance(q,w),g=k*exp(-d*d*7.);vec3 c;${body}gl_FragColor=vec4(fin(c,gl_FragCoord.xy),1.);}`;

export const SHADERS: Record<string, { scale: number; code: string }> = {
  // Slow coloured glass. The pointer presses into it, and light gathers at the rim.
  liquid: { scale: 0.5, code: main(`
    vec2 o=normalize(q-w+1e-4)*g*.22;vec2 p=(q-o)*1.25;
    vec2 e=vec2(fbm(p+t*.05),fbm(p+4.7-t*.04));float f=fbm(p*1.1+e*2.1+t*.03);
    c=mix(vec3(.10,.08,.30),vec3(.36,.24,.86),smoothstep(.2,.62,f));c=mix(c,vec3(.18,.50,1.),smoothstep(.35,.75,e.x)*.85);c=mix(c,vec3(.10,.80,.98),smoothstep(.52,.85,e.y*f*2.)*.8);
    float s=pow(1.-abs(2.*fract(f*3.+e.x)-1.),9.);c+=s*.10;c+=k*.22*smoothstep(.07,.0,abs(d-.25))*(.5+.5*dot(normalize(q-w+1e-4),vec2(-.7,.7)));`) },
  aurora: { scale: 0.5, code: main(`
    c=mix(vec3(.015,.03,.08),vec3(.03,.07,.16),u.y);vec2 st=floor(gl_FragCoord.xy/1.5);float s=step(.9985,h(st));c+=s*(.35+.35*sin(t*1.5+h(st+3.)*40.))*u.y;
    for(int i=0;i<4;i++){float z=float(i),y=.36+.1*z+.13*sin(u.x*(2.2+z*.4)+t*.16+z*1.9)+.16*(n(vec2(u.x*2.6+t*.09,z*9.))-.5)+(m.y-.5)*.10*k+g*.06;
    float b=u.y-y,l=b>0.?exp(-b*4.2):exp(b*26.);l*=.55+.6*n(vec2(u.x*22.+z*5.,t*.35+z));
    c+=l*mix(vec3(.08,.85,.55),vec3(.45,.28,.95),clamp(z/3.+b*1.6,0.,1.))*(.42+g*.4);}`) },
  silk: { scale: 0.5, code: main(`
    vec2 p=q*2.2;p+=g*.35*(q-w);for(int i=1;i<5;i++){float z=float(i);p.x+=.42/z*sin(z*1.7*p.y+t*.17+z);p.y+=.42/z*cos(z*1.5*p.x+t*.13);}
    float f=.5+.5*sin(p.x+p.y),v=.5+.5*sin(p.x*1.7-p.y);c=mix(vec3(.16,.05,.22),vec3(.78,.25,.52),f);c=mix(c,vec3(.98,.55,.40),v*f*.65);c*=.62+.5*pow(v,2.);c+=pow(f*v,7.)*.45+g*.09;`) },
  stars: { scale: 1, code: main(`
    c=mix(vec3(.02,.02,.06),vec3(.05,.06,.17),fbm(q*1.6+t*.01));c+=vec3(.20,.10,.32)*pow(fbm(q*2.1-t*.012+3.),3.);
    for(int i=0;i<4;i++){float z=float(i)+1.;vec2 p=(q+vec2(t*.0035*z,0.)-(m-.5)*k*.018*z)*(26.-z*4.),j=floor(p),f=fract(p)-.5;float x=h(j+z*17.);
    if(x>.86){vec2 o=(vec2(h(j+1.3),h(j+7.7))-.5)*.7;float b=length(f-o);float l=smoothstep(.055*z*.5,0.,b)+.16*exp(-b*b*(130.-z*18.));c+=l*(.45+.55*sin(t*(.6+x*2.)+x*60.))*mix(vec3(.7,.82,1.),vec3(1.,.86,.72),h(j+2.))*(1.+g*1.5);}}`) },
  tide: { scale: 0.75, code: main(`
    c=mix(vec3(.05,.30,.40),vec3(.02,.10,.20),u.y);c+=vec3(.95,.72,.45)*.20*exp(-distance(u,vec2(.7,.78))*3.4);
    for(int i=0;i<6;i++){float z=float(i),y=.70-z*.105+.040*sin(u.x*(4.+z*.9)+t*(.22+z*.05)+z*2.1)+.022*sin(u.x*(9.-z)-t*.3+z)+g*.055;
    float e=smoothstep(.0,.004,y-u.y);vec3 b=mix(vec3(.12,.50,.58),vec3(.01,.10,.18),z/5.);b+=.11*smoothstep(.05,0.,y-u.y);c=mix(c,b,e*.86);}`) },
  bokeh: { scale: 0.5, code: main(`
    c=mix(vec3(.07,.04,.13),vec3(.13,.07,.24),u.y);for(int i=0;i<18;i++){float z=float(i),x=h(vec2(z,1.7)),y=h(vec2(z,9.1)),s=.05+.11*h(vec2(z,4.4));
    vec2 o=vec2(fract(x+t*.006*(.4+y))*1.3-.15,fract(y+t*.009*(.3+x))*1.4-.2)*a;vec2 v=o-w;o+=normalize(v+1e-4)*k*.12*exp(-dot(v,v)*9.);float b=distance(q,o);
    float l=smoothstep(s,s*.82,b)*(.35+.65*smoothstep(s*.4,s,b));vec3 e=mix(vec3(.98,.55,.35),mix(vec3(.55,.35,1.),vec3(.2,.7,1.),x),y);c+=e*l*(.13+.10*sin(t*.4+z));}`) },
};
