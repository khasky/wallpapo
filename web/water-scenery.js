const WATER_SCENERY_SHADER = `uniform vec4 uWater;
uniform vec3 uKoi[12];

vec3 waterColor(vec2 p) {
    float bank = mix(fieldS(uFA,p),fieldS(uFB,p),uMix);
    float wash=N(p,480.).g*.65+N(p,90.).r*.35;
#if WATER_SCENE == 1
    float t=uTime*uWater.z;
    float deep=smoothstep(0.,uWater.y,bank);
    vec3 water=mix(vec3(.46,.82,.73),vec3(.12,.45,.53),deep)*(.89+.14*wash);
    vec2 cell=floor(p/33.);
    vec2 q=mod(p,33.)-vec2(7.+18.*hash2(cell+uSeed),8.+16.*hash2(cell+12.));
    float stone=length(q/vec2(9.,5.))+N(p,35.).b*.22;
    float shallow=1.-smoothstep(0.,max(1.,uWater.x),bank);
    water=mix(water,mix(vec3(.30,.49,.41),vec3(.58,.67,.50),smoothstep(-3.,3.,-q.y)),shallow*(1.-smoothstep(.82,1.,stone)));
    water+=.08*smoothstep(.78,.99,sin(p.y*.13+N(p,140.).r*8.+t))*(.22+.78*shallow);
    for(int i=0;i<10;i++){
        if(float(i)>=uWater.w)break;
        float f=float(i);
        vec2 origin=vec2(mod(hash2(vec2(f,uSeed))*(uRes.x+190.)+t*3.,uRes.x+190.)-95.,uRes.y*hash2(vec2(uSeed+9.,f)));
        vec2 c=p-origin;
        c.x+=2.6*sin(p.y*.19+t*.8);
        float cloud=min(length(c/vec2(44.,17.)),min(length((c+vec2(21.,5.))/vec2(23.,18.)),length((c-vec2(9.,-11.))/vec2(22.,21.))));
        water=mix(water,vec3(.84,.92,.89),.73*(1.-smoothstep(.93,1.,cloud)));
    }
    vec3 grass=mix(vec3(.47,.64,.36),vec3(.78,.83,.53),wash);
    grass=mix(grass,vec3(.34,.51,.29),grassInk(p)*.36);
    return mix(grass,water,smoothstep(-2.,3.,bank));
#else
    vec3 col=mix(vec3(.21,.40,.36),vec3(.42,.62,.50),wash);
    for(int i=0;i<12;i++){
        if(float(i)>=uWater.y)break;
        vec2 delta=p-uKoi[i].xy;
        if(max(abs(delta.x),abs(delta.y))>44.)continue;
        float a=uKoi[i].z;
        vec2 q=vec2(dot(delta,vec2(cos(a),sin(a))),dot(delta,vec2(-sin(a),cos(a))));
        float wave=fract(uTime*.48+float(i)*.37);
        float ring=abs(length(delta)-40.*wave);
        col=mix(col,vec3(.73,.83,.72),.29*(1.-wave)*(1.-smoothstep(.45,1.4,ring)));
        q.y+=sin(uTime*4.+q.x*.12)*smoothstep(0.,16.,-q.x)*3.;
        float body=min(length(q/vec2(14.,5.4)),length((q+vec2(14.,0.))/vec2(5.,4.)));
        vec3 scales=mix(vec3(.96,.86,.69),vec3(.88,.39,.15),smoothstep(.40,.53,N(q+float(i)*35.,28.).g));
        col=mix(col,scales,.92*(1.-smoothstep(.84,1.,body)));
    }
    for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++){
        vec2 cell=floor(p/58.)+vec2(x,y);
        float seed=hash2(cell+uSeed);
        if(seed>=uWater.x)continue;
        vec2 center=(cell+.20+.60*vec2(hash2(cell+11.),hash2(cell-18.)))*58.;
        float field=mix(fieldS(uFA,center),fieldS(uFB,center),uMix);
        float radius=(14.+12.*seed)*smoothstep(0.,35.,field);
        if(radius<1.)continue;
        vec2 q=(p-center)/radius;
        float r=length(q), angle=atan(q.y,q.x)+seed*6.;
        float wedge=smoothstep(.04,.15,abs(sin(angle*.5)));
        float leaf=wedge*(1.-smoothstep(.94,1.,r));
        vec3 leafCol=mix(vec3(.27,.49,.32),vec3(.57,.69,.40),seed+.12*sin(angle*10.));
        col=mix(col,leafCol,leaf);
        if(hash2(cell+78.)<uWater.z){
            vec2 b=q-vec2(.19,-.18);
            float petal=length(b)/(.24+.10*cos(7.*atan(b.y,b.x)+seed));
            col=mix(col,mix(vec3(.95,.62,.69),vec3(1.,.88,.85),petal),1.-smoothstep(.90,1.,petal));
            col=mix(col,vec3(.98,.79,.35),1.-smoothstep(.06,.10,length(b)));
        }
    }
    return col;
#endif
}`;

const koiUniforms = new Float32Array(36);
const koiSchool = [];
function updateKoi(now, count) {
    for (let i = 0; i < count; i++) {
        let fish = koiSchool[i];
        if (!fish) {
            const phase = i * 2.39996 + seed % 37;
            fish = koiSchool[i] = {x: W*(.5+.42*Math.sin(phase)), y: H*(.5+.42*Math.cos(phase*1.7)), angle: phase, last: now};
        }
        const dt = Math.min(.08, Math.max(0,(now-fish.last)/1000));
        fish.last = now;
        const lookX=fish.x+32*Math.cos(fish.angle), lookY=fish.y+32*Math.sin(fish.angle);
        let dx=Math.cos(fish.angle), dy=Math.sin(fish.angle);
        if (curS(lookX,lookY)<36) {
            const gx=curS(lookX+8,lookY)-curS(lookX-8,lookY);
            const gy=curS(lookX,lookY+8)-curS(lookX,lookY-8);
            const magnitude=Math.max(1,Math.hypot(gx,gy));
            dx+=2*gx/magnitude; dy+=2*gy/magnitude;
        }
        dx+=(lookX<22?2:lookX>W-22?-2:0);
        dy+=(lookY<22?2:lookY>H-22?-2:0);
        const turn=Math.atan2(dy,dx)-fish.angle;
        fish.angle+=dt*(2.3*Math.atan2(Math.sin(turn),Math.cos(turn))+.25*Math.sin(now*.0007+i));
        fish.x=Math.max(0,Math.min(W,fish.x+19*dt*Math.cos(fish.angle)));
        fish.y=Math.max(0,Math.min(H,fish.y+19*dt*Math.sin(fish.angle)));
        koiUniforms[3*i]=fish.x; koiUniforms[3*i+1]=fish.y; koiUniforms[3*i+2]=fish.angle;
    }
    return koiUniforms;
}
