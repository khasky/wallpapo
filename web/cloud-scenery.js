const CLOUD_SCENERY_SHADER = `uniform vec4 uDetails;
uniform float uBirds, uWorldScale;
uniform vec4 uWorld;

float ellipse(vec2 p, vec2 radii) {
    return 1.0 - smoothstep(0.84, 1.0, length(p / radii));
}

vec3 scenery(vec2 p) {
#if CLOUD_SCENE == 1
    float dusk = float(uDetails.x == 2.0);
    float night = float(uDetails.x == 3.0);
    vec3 zenith = mix(vec3(.18,.57,.92),vec3(.37,.27,.57),dusk);
    vec3 horizon = mix(vec3(.69,.88,1.),vec3(1.,.65,.45),dusk);
    vec3 col = mix(mix(zenith,horizon,p.y/uWorld.zw.y),mix(vec3(.035,.06,.17),vec3(.16,.22,.40),p.y/uWorld.zw.y),night);
    if (night > .5) {
        vec2 cell = floor(p/44.);
        float random = hash2(cell+uSeed);
        vec2 star = mod(p,44.) - (5.+34.*vec2(random,hash2(cell+2.4)));
        float r = length(star);
        col += vec3(.8,.85,.98) * (1.-smoothstep(0.,uDetails.w*2.+.01,r)) * random * (.75+.25*sin(uTime*.7+random*32.));
        vec2 moon = p - uWorld.zw*vec2(.77,.19);
        col += vec3(.91,.90,.73)*ellipse(moon,vec2(25.))*(1.-ellipse(moon-vec2(10.,-6.),vec2(23.)))*uDetails.z;
    } else if (uDetails.y > 0.) {
        float cycle = uDetails.y == 2. ? 42. : 115.;
        vec2 q = p - vec2(mod(uTime,cycle)*54.-30.,uWorld.zw.y*.16);
        col = mix(col,vec3(.90,.95,1.),float(q.x < -10. && q.x > -115.)*exp(q.x/62.)*ellipse(vec2(0.,q.y),vec2(1.,2.3)));
        float plane = max(ellipse(q,vec2(12.,2.7)),ellipse(vec2(q.x+abs(q.y)*.46,q.y),vec2(2.3,10.)));
        col = mix(col,vec3(.90,.92,.94),plane);
    }
#else
    float depth = N(p,1250.).r;
    vec3 col = mix(vec3(.14,.63,.81),vec3(.055,.36,.66),depth);
    float wave = sin(p.y*.11+uTime*.8+N(p,100.).r*10.);
    col += vec3(.09,.12,.12)*smoothstep(.89,1.,wave)*smoothstep(.52,.80,N(p+uTime*2.,180.).g);
    for(int i=0;i<16;i++) {
        float f=float(i); bool yacht=i>=8;
        if ((yacht ? f-8. : f) >= (yacht ? uDetails.y : uDetails.x)) continue;
        vec2 origin = vec2(hash2(vec2(f,uSeed)),hash2(vec2(uSeed,f+12.)))*uWorld.zw;
        vec2 q=p-vec2(mod(origin.x+uTime*(yacht?12.:5.),uWorld.zw.x+100.)-50.,origin.y+sin(uTime*.06+f)*8.);
        if(abs(q.x)>45. || abs(q.y)>18.) continue;
        float wake = ellipse(q+vec2(20.,0.),vec2(25.,4.))*.35;
        col=mix(col,vec3(.8,.94,.98),wake);
        col=mix(col,vec3(.95,.95,.90),ellipse(q,vec2(13.,4.5)));
        if (yacht) col=mix(col,vec3(.25,.35,.42),ellipse(q,vec2(6.,2.6)));
        else if(q.y<0. && q.y> -16. && q.x < 1. && q.x > -(q.y+16.)*.62) col=vec3(.96,.92,.78);
    }
#endif
    for(int i=0;i<8;i++){
        if(float(i)>=uBirds)break;
#if CLOUD_SCENE == 1
        if(night>.5)break;
#endif
        float f=float(i), phase=uTime*.28+f*3.3;
        vec2 q=p-vec2(mod(uTime*16.+hash2(vec2(f,uSeed))*uWorld.zw.x,uWorld.zw.x+32.)-16.,uWorld.zw.y*(.2+.49*hash2(vec2(f,7.)))+sin(phase)*16.);
        if(abs(q.x)<8.) {
            float wing=q.y+sin(abs(q.x)*.41)*(.9+sin(phase)*1.2);
            col=mix(col,vec3(.48,.55,.63),1.-smoothstep(.6,1.6,abs(wing)));
        }
    }
    return col;
}`;
