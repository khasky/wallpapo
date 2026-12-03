const CARTOGRAPHY_SHADER = `uniform vec3 uMapOptions;
const vec3 pen = vec3(.27,.25,.21);
float lineMask(float d,float w){return 1.-smoothstep(w,w+.85,abs(d));}
float mapField(vec2 p){return mix(fieldS(uFA,p),fieldS(uFB,p),uMix);}
vec3 townColor(vec2 p){
    float field=mapField(p);
    vec2 grid=p+vec2(.12*p.y+8.*sin(p.y*.011),-.16*p.x+5.*sin(p.x*.014));
    vec2 block=floor(grid/vec2(136.,96.)),tile=mod(grid,vec2(136.,96.));
    float road=min(min(tile.x,136.-tile.x),min(tile.y,96.-tile.y));
    float paper=N(p,90.).b;
    vec3 col=mix(vec3(.85,.81,.68),vec3(.97,.93,.79),paper);
    col=mix(col,vec3(.72,.67,.53),lineMask(road-6.,.7));
    vec2 paving=fract(grid/vec2(11.,8.)+vec2(.5*mod(floor(grid.y/8.),2.),0.));
    col*=1.-.07*max(lineMask(paving.x*11.,.2),lineMask(paving.y*8.,.25));
    vec2 lot=floor(tile/vec2(34.,48.));
    float rand=hash2(block*7.+lot+uSeed);
    vec2 q=mod(tile,vec2(34.,48.))-vec2(17.,24.);
    vec2 size=vec2(10.+3.*rand,9.+5.*rand);
    float occupancy=smoothstep(-2.,18.,field);
    vec2 b=abs(q)-size;
    float roof=max(b.x,b.y),wall=max(b.x,abs(q.y-4.)-size.y);
    vec3 ink=pen, facade=vec3(.83,.79,.67),shingle=vec3(.76,.66,.52);
#if CHART == 2
    facade=mix(vec3(.90,.72,.45),vec3(.65,.80,.83),rand);
    shingle=mix(vec3(.66,.28,.20),vec3(.86,.51,.32),rand);
#endif
    vec3 house=mix(col,col*.8,(1.-smoothstep(0.,1.,max(abs(q.x-3.)-size.x,abs(q.y-6.)-size.y)))*.65);
    house=mix(house,ink,1.-smoothstep(0.,1.,wall));
    house=mix(house,facade,1.-smoothstep(-1.4,-.6,wall));
    house=mix(house,ink,lineMask(mod(q.x+size.x,7.)-2.,.7)*float(q.y>size.y && wall< -1.));
    house=mix(house,ink,1.-smoothstep(0.,1.,roof));
    float ridge=abs(q.x)*.33;
    vec3 roofPaint=shingle*(q.x>0.? .91:1.05);
    roofPaint*=1.-.13*lineMask(mod(q.y+ridge,4.)-2.,.25);
    house=mix(house,roofPaint,1.-smoothstep(-1.5,-.7,roof));
    house=mix(house,ink,.6*lineMask(q.x,.45)*float(roof< -1.));
    col=mix(col,house,occupancy*smoothstep(4.,9.,road));
#if CHART == 1
    for(int i=0;i<5;i++){
        if(float(i)>=uMapOptions.x)break;
        float f=float(i),y=(f+.55)*uRes.y/(uMapOptions.x+.1)+19.*sin(grid.x*.009+f);
        float dist=abs(grid.y-y);
        vec3 channel=mix(vec3(.62,.77,.74),vec3(.82,.86,.77),.35+.25*sin(grid.x*.13+grid.y+uTime));
        col=mix(col,pen,1.-smoothstep(7.,8.,dist));
        col=mix(col,channel,1.-smoothstep(5.8,6.7,dist));
        float bridge=lineMask(tile.x-2.,3.5)*float(dist<9.);
        col=mix(col,vec3(.65,.52,.36),bridge);
        vec2 boat=vec2(mod(grid.x-uTime*(3.+f)+f*79.,300.)-150.,grid.y-y);
        col=mix(col,pen,1.-smoothstep(.8,1.,length(boat/vec2(6.,2.4))));
    }
#endif
    return col;
}

float coast(vec2 p){
    float f=mapField(p);
    float islands=(N(p,650.).r-.50)*180.+(N(p,133.).g-.5)*33.;
#if CHART == 3
    return min(f,islands+23.);
#else
    return max(-f,islands-28.);
#endif
}
vec3 atlasColor(vec2 p){
    float land=coast(p),noise=N(p,145.).g,grain=hash2(floor(p));
    vec3 parchment=vec3(.90,.83,.66)*(.95+.07*noise+.025*grain);
    vec3 sea=parchment*vec3(.79,.91,.91);
    sea*=1.-.12*lineMask(mod(land+200.,5.)-2.5,.55)*(1.-smoothstep(0.,22.,abs(land)));
    vec3 col=mix(sea,parchment,smoothstep(-.7,.7,land));
    col=mix(col,pen,lineMask(land,.7)*.85);
    vec2 grid=p+vec2(0.,15.*sin(p.x*.013));
    vec2 cell=floor(grid/vec2(160.,110.)),q=mod(grid,vec2(160.,110.))-vec2(80.,55.);
    float route=sin(q.x*.03927)*12., h=hash2(cell+uSeed);
#if CHART == 3
    float routeMask=smoothstep(1.,7.,land);
#else
    float routeMask=1.-smoothstep(-7.,-1.,land);
#endif
    col=mix(col,pen,.48*routeMask*lineMask(q.y-route,.65)*float(mod(q.x,7.)<3.));
    if(land>1. && abs(q.x)<17. && abs(q.y)<10.){
        float houseX=mod(q.x+17.,8.)-4.;
        float roof=-5.+abs(houseX);
        if(abs(houseX)<3.5 && q.y>roof && q.y<4.)col=q.y<0.? pen:mix(parchment,pen,.34);
    }
#if CHART == 3
    for(int i=0;i<8;i++){
        if(float(i)>=uMapOptions.z)break;
        float f=float(i);
        vec2 wagon=vec2(mod((.17+f*.38)*uRes.x+uTime*(4.+f*.3),uRes.x),
                        min(uRes.y-1.,55.+110.*floor(hash2(vec2(f,uSeed))*uRes.y/110.)));
        wagon.y+=12.*sin((mod(wagon.x,160.)-80.)*.03927)-15.*sin(wagon.x*.013);
        vec2 cart=p-wagon;
        if(land>0. && abs(cart.x)<5. && abs(cart.y)<2.8)col=pen;
        if(land>0. && length((cart-vec2(7.,0.))/vec2(3.,1.7))<1.)col=pen;
    }
#else
    if(abs(land)<13. && abs(q.x)<5. && abs(q.y)<12.){
        float width=2.5+q.y*.09;
        if(abs(q.x)<width && q.y> -8.)col=mod(q.y+12.,6.)<2. ? pen:parchment;
        if(abs(q.x)<4.-abs(q.y+8.) && q.y< -6.)col=pen;
    }
    if(land< -12. && h>.83 && abs(q.x)<13. && abs(q.y-24.)<7.)
        col=mix(col,pen,.8*lineMask(q.y-24.+abs(sin(q.x*.38))*4.,.75));
#endif
    for(int i=0;i<10;i++){
        if(float(i)>=uMapOptions.y)break;
        float f=float(i);
        vec2 ship=vec2(mod(hash2(vec2(f+1.,uSeed))*uRes.x+uTime*(2.+f*.23),uRes.x),
                       hash2(vec2(uSeed+7.,f))*uRes.y+sin(uTime*.7+f)*1.5);
        vec2 v=p-ship;
        if(land>=0. || abs(v.x)>13. || abs(v.y)>14.)continue;
        if(v.y>0. && v.y<4. && abs(v.x)<11.-v.y)col=pen;
        float mast=mod(v.x+10.,7.)-3.5;
        if(abs(v.x)<10. && v.y<0. && v.y> -10. && abs(mast)<.7)col=pen;
        if(v.y< -2. && v.y> -9. && mast> -2.9 && mast<2.7+.22*v.y)col=mix(parchment,pen,.17);
    }
    return col;
}`;
