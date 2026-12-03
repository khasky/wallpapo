const FOREST_SCENERY_SHADER = `uniform float uWind, uBirdCount;
const vec2 groveCell = vec2(67., 55.);

vec2 treePosition(vec2 cell) {
    vec2 jitter = vec2(hash2(cell+uSeed),hash2(cell+uSeed+17.));
    return groveCell*(cell+.18+.64*jitter);
}

float canopyScale(vec2 root) {
    float field = mix(fieldS(uFA,root),fieldS(uFB,root),uMix);
    return smoothstep(3.,45.,field);
}

float branch(vec2 p, vec2 a, vec2 b) {
    vec2 ab=b-a;
    return length(p-a-ab*clamp(dot(p-a,ab)/dot(ab,ab),0.,1.));
}

vec2 crownOffset(vec2 cell) {
    float phase=hash2(cell+uSeed)*6.283;
    return vec2(uWind*(sin(uTime*1.1+phase)+.34*sin(uTime*1.8+phase))*1.8,-24.);
}

vec3 forestColor(vec2 p) {
    float paper = N(p,260.).r*.6+N(p,65.).b*.4;
#if PINK_GROVE
    vec3 ground=mix(vec3(.90,.84,.76),vec3(1.,.95,.89),paper);
#else
    vec3 ground=mix(vec3(.53,.66,.38),vec3(.82,.85,.53),paper);
#endif
    vec3 col=ground;
    vec2 base=floor(p/groveCell);
    for(int y=-1;y<=1;y++) for(int x=-1;x<=1;x++) {
        vec2 cell=base+vec2(x,y),root=treePosition(cell);
        float n=hash2(cell+uSeed+9.);
        float growth=canopyScale(root);
        if(growth<.01)continue;
        vec2 q=(p-root)/(growth*(.78+n*.36));
        if(abs(q.x)>34.||q.y< -57.||q.y>10.)continue;
        vec2 crown=crownOffset(cell);
        float shadow=length((q-vec2(8.,1.))/vec2(24.,8.));
        col*=1.-.14*(1.-smoothstep(.6,1.,shadow));
        float bark=min(branch(q,vec2(0.,2.),crown),branch(q,vec2(0.,-9.),crown+vec2(11.,4.)));
        col=mix(col,vec3(.33,.25,.22),1.-smoothstep(.75,1.65,bark));
        vec2 c=q-crown;
        float blot=min(length(c/vec2(18.,22.)),min(length((c+vec2(11.,-3.))/vec2(13.,15.)),length((c-vec2(11.,5.))/vec2(14.,13.))));
        float pigment=N(q+root*.2,29.).b;
#if PINK_GROVE
        vec3 leaf=mix(vec3(.84,.42,.51),vec3(.98,.70,.73),n*.6+pigment*.4);
        float wash=1.-smoothstep(.88,1.06,blot+pigment*.06);
        col=mix(col,leaf,wash*.72);
        col=mix(col,vec3(1.,.82,.82),.30*(1.-smoothstep(.60,.94,length((c+vec2(5.,8.))/vec2(15.,13.)))));
#else
        vec3 leaf=mix(vec3(.13,.37,.25),vec3(.38,.60,.31),n);
        leaf+=.13*(1.-smoothstep(.34,.94,length((c+vec2(6.,8.))/vec2(17.,19.))))+.04*pigment;
        col=mix(col,leaf,1.-smoothstep(.94,1.02,blot));
#endif
    }
    for(int i=0;i<12;i++){
        if(float(i)>=uBirdCount)break;
        float f=float(i),phase=mod(uTime+f*4.7,22.);
        vec2 a=floor(vec2(hash2(vec2(f,uSeed)),hash2(vec2(uSeed+2.,f)))*uRes/groveCell);
        vec2 b=a+vec2(1.,0.);
        vec2 ra=treePosition(a),rb=treePosition(b);
        float ga=canopyScale(ra),gb=canopyScale(rb);
        if(min(ga,gb)<.6)continue;
        float travel=smoothstep(8.,10.,phase)-smoothstep(19.,21.,phase);
        vec2 perchA=ra+(crownOffset(a)-vec2(0.,16.))*ga*(.78+.36*hash2(a+uSeed+9.));
        vec2 perchB=rb+(crownOffset(b)-vec2(0.,16.))*gb*(.78+.36*hash2(b+uSeed+9.));
        vec2 q=p-mix(perchA,perchB,travel)+vec2(0.,sin(travel*3.14159)*25.);
        float bird=length(q/vec2(3.7,2.5));
        if(travel>.001 && travel<.999)bird=min(bird,length(vec2(q.x/7.,(q.y+abs(sin(q.x*.45))*2.*sin(uTime*13.))/1.3)));
        col=mix(col,vec3(.20,.18,.19),1.-smoothstep(.72,1.14,bird));
    }
    return col;
}`;
