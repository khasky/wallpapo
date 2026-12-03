(() => {
    const settings = {};
    let rawIcons = [], paused = false;
    const emit = (type,detail) => dispatchEvent(new CustomEvent('wallpapo:'+type,{detail}));
    const send = data => parent.postMessage(data,'https://app.local');
    function icons() {
        const k=devicePixelRatio||1;
        window.wallpapoIcons = settings.adaptive===0 ? [] : rawIcons.map(([px,py,r,b])=>({
            px,py,pw:r-px,ph:b-py,x:px/k,y:py/k,w:(r-px)/k,h:(b-py)/k
        }));
        emit('icons',window.wallpapoIcons);
    }
    window.wallpapoSettings=settings;window.wallpapoIcons=[];window.wallpapoPaused=false;
    let hovered=null;
    window.wallpapoPointer={x:0,y:0,down:false,inside:false};
    function pointer(m) {
        const old=window.wallpapoPointer, click=m.t==='pointerClick', k=devicePixelRatio||1;
        const state={x:Number.isFinite(m.x)?m.x/k:old.x,y:Number.isFinite(m.y)?m.y/k:old.y,
            down:!!m.down,inside:click||!!m.inside};
        const target=state.inside?document.elementFromPoint(state.x,state.y):null;
        function mouse(node,type,related=null) {
            if (!node) return;
            const options={clientX:state.x,clientY:state.y,bubbles:!['mouseenter','mouseleave'].includes(type),
                buttons:state.down?1:0,button:0,relatedTarget:related};
            node.dispatchEvent(type==='pointermove'?new PointerEvent(type,{...options,pointerType:'mouse'}):new MouseEvent(type,options));
        }
        if(click){mouse(target,'click');emit('click',{x:state.x,y:state.y,button:0});return;}
        window.wallpapoPointer=state;
        if(target!==hovered){
            mouse(hovered,'mouseout',target);mouse(hovered,'mouseleave',target);
            mouse(target,'mouseover',hovered);mouse(target,'mouseenter',hovered);hovered=target;
        }
        if(state.inside){mouse(target,'pointermove');mouse(target,'mousemove');
            if(old.down!==state.down)mouse(target,state.down?'mousedown':'mouseup');
        }
        emit('pointer',state);
    }
    let recording=false;
    function capture(type) {
        const canvas=document.querySelector('canvas');
        if(!canvas) {send(type+'|error|No canvas available for export');return;}
        try {
            const thumb=document.createElement('canvas');thumb.width=Math.min(520,canvas.width);thumb.height=Math.max(1,Math.round(canvas.height*thumb.width/canvas.width));
            thumb.getContext('2d').drawImage(canvas,0,0,thumb.width,thumb.height);
            const poster=thumb.toDataURL('image/jpeg',.85);
            if(type==='snapshot'){send('snapshot|'+poster+'|'+canvas.toDataURL('image/png'));return;}
            if(recording)return;
            const stream=canvas.captureStream(30),rec=new MediaRecorder(stream),chunks=[];
            recording=true;
            rec.ondataavailable=e=>{if(e.data.size)chunks.push(e.data)};
            rec.onstop=()=>{recording=false;stream.getTracks().forEach(t=>t.stop());const fr=new FileReader();
                fr.onload=()=>send('record|'+rec.mimeType.split(';')[0]+'|'+poster+'|'+fr.result);
                fr.onerror=()=>send('record|error|Cannot read video');fr.readAsDataURL(new Blob(chunks,{type:rec.mimeType}));};
            rec.start();setTimeout(()=>{if(rec.state==='recording')rec.stop()},12000);
        }catch(e){recording=false;send(type+'|error|'+e.message);}
    }
    addEventListener('message',event=>{
        if(event.source!==parent || event.origin!=='https://app.local')return;
        const m=event.data;
        if(!m || typeof m!=='object')return;
        if(m.t==='pointer'||m.t==='pointerClick')pointer(m);
        if(m.t==='icons'){rawIcons=m.vis && Array.isArray(m.r)?m.r:[]; icons();}
        if(m.t==='reset'){Object.keys(settings).forEach(k=>delete settings[k]);emit('reset',{});}
        if(m.t==='settings'||m.t==='reset'){
            Object.assign(settings,m.v||{});
            document.documentElement.style.filter='brightness('+Math.max(.3,Math.min(1,(settings.brightness??100)/100))+')';
            emit('settings',{...settings});icons();
        }
        if(m.t==='pause'){paused=!!m.v;window.wallpapoPaused=paused;emit('pause',paused);}
        if(m.t==='snapshot'||m.t==='record')capture(m.t);
        if(m.t==='displayLayout'){window.wallpapoDisplayLayout=m;emit('displayLayout',m);}
        if(m.t==='fps')emit('fps',m.v);
    });
    addEventListener('DOMContentLoaded',()=>send('ready'),{once:true});
})();
