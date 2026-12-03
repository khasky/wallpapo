function glassField(rects) {
    const s = new Float32Array(Gw*Gh).fill(64);
    for (const r of rects) {
        const w=r.hw+P.pad, h=r.hh+P.pad, radius=Math.min(P.radius,w,h);
        const left=Math.max(0,Math.floor((r.cx-w-64)/STEP)), right=Math.min(Gw-1,Math.ceil((r.cx+w+64)/STEP));
        const top=Math.max(0,Math.floor((r.cy-h-64)/STEP)), bottom=Math.min(Gh-1,Math.ceil((r.cy+h+64)/STEP));
        for (let y=top;y<=bottom;y++) for(let x=left;x<=right;x++) {
            const a=Math.abs(x*STEP-r.cx)-w+radius,b=Math.abs(y*STEP-r.cy)-h+radius;
            const distance=Math.hypot(Math.max(a,0),Math.max(b,0))+Math.min(0,Math.max(a,b))-radius;
            const i=y*Gw+x;
            s[i]=Math.min(s[i],distance);
        }
    }
    return {s};
}

const OPTICAL_SHADER = `
uniform vec4 uOptics;
uniform float uStyle;
float clearance(vec2 p){return mix(fieldS(uFA,p),fieldS(uFB,p),uMix);}
vec3 twilight(vec2 p){
    vec2 uv=p/uRes;
    float wave=sin(uv.x*5.+uTime*.045)*.025;
    float horizon=.49+wave;
    vec3 rose=vec3(.93,.64,.75),blue=vec3(.26,.40,.72);
    float dist=abs(uv.y-horizon);
    vec3 c=mix(rose,blue,smoothstep(.01,.55,dist));
    float glint=exp(-abs(uv.x-.69)*4.-dist*5.);
    c+=vec3(.20,.13,.07)*glint;
    if(uv.y>horizon)c*=.90+.035*sin(dist*90.+3.*sin(uv.x*6.)+uTime*.25);
    return c;
}
vec3 opticalColor(vec2 p){
#if OPTICAL == 2
    float dist=clearance(p);
    vec3 outside=twilight(p);
    if(dist>4.)return outside;
    vec2 grad=vec2(clearance(p+vec2(2.,0.))-clearance(p-vec2(2.,0.)),clearance(p+vec2(0.,2.))-clearance(p-vec2(0.,2.)))*.25;
    vec2 q=p+grad*(uOptics.y*.36)*exp(-abs(dist)*.09);
    float stepSize=uStyle==2.?uOptics.x*.05:uOptics.x*.30;
    vec3 lens=(2.*twilight(q)+twilight(q+vec2(stepSize,0.))+twilight(q-vec2(stepSize,0.))+twilight(q+vec2(0.,stepSize))+twilight(q-vec2(0.,stepSize)))/6.;
    lens=mix(lens,uStyle==1.?vec3(.04,.09,.18):vec3(.90,.95,.99),uOptics.z*.009+(uStyle==2.?0.:.14));
    lens+=vec3(.33)*exp(-abs(dist+1.5)*.60)*(.55+.4*dot(grad,vec2(-.7,-.7)));
    return mix(outside,lens,1.-smoothstep(-1.,2.,dist));
#else
    float t=uTime*uOptics.y;
    float cloud=N(p+vec2(t*2.,0.),720.).b*.68+N(p-t,230.).r*.32;
    vec3 col=vec3(.045,.052,.14)+vec3(.32,.095,.36)*smoothstep(.27,.78,cloud)*uOptics.x;
    vec2 cell=floor(p/32.), star=mod(p,32.)-vec2(5.+21.*hash2(cell+uSeed),5.+21.*hash2(cell+9.));
    float lum=hash2(cell+4.);
    if(lum>.64){
        vec2 ray=abs(star)/uOptics.w;
        col+=vec3(.87,.84,.65)*exp(-min(ray.x+ray.y*3.,ray.y+ray.x*3.))*(.85+.15*sin(t+lum*30.));
    }
    for(int i=0;i<10;i++){
        if(float(i)>=uOptics.z)break;
        vec2 origin=vec2((mod(float(i),4.)+.3+.4*hash2(vec2(uSeed,float(i))))*.25,(floor(float(i)/4.)+.25+.5*hash2(vec2(float(i),uSeed))))/vec2(1.,3.)*uRes;
        float radius=(19.+24.*hash2(vec2(float(i),uSeed+12.)))*smoothstep(0.,55.,clearance(origin));
        if(radius<1.)continue;
        vec2 q=(p-origin)/radius;
        float ring=length(vec2(q.x*.62,(q.y+q.x*.30)*2.7));
        float globe=length(q);
        if(globe<1.){
            float marble=sin(q.y*11.+N(p+t*.25,44.).r*4.5);
            vec3 pigment=mix(vec3(.45,.42,.70),vec3(.93,.66,.55),.5+.5*marble);
            col=mix(col,pigment*(.90-.25*q.x-.20*q.y),1.-smoothstep(.94,1.,globe));
        }
        if(mod(float(i),2.)==0. && (q.y+q.x*.30>0.||globe>1.))col=mix(col,vec3(.72,.86,.89),1.-smoothstep(.04,.12,abs(ring-1.)));
    }
    if(uStyle>0.){
        float x=mod(t*23.,uRes.x*(uStyle==1.?3.:1.4)+60.)-30.;
        vec2 center=vec2(x,uRes.y*(.48+.19*sin(x*.005)));
        vec2 q=p-center;
        float visibility=smoothstep(0.,32.,clearance(center));
        float hull=length(q/vec2(16.,4.)),dome=length((q+vec2(0.,3.))/vec2(7.,5.));
        col=mix(col,vec3(.83,.83,.61),visibility*(1.-smoothstep(.83,1.,min(hull,dome))));
    }
    return col;
#endif
}
`;
