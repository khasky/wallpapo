// Exports temporarily need frames even when the wallpaper is covered.
function createSceneClock(render, resetTime) {
    let handle = null, paused = false, exports = 0;
    function sync() {
        if (paused && exports === 0) {
            if (handle !== null) cancelAnimationFrame(handle);
            handle = null;
            resetTime();
        } else if (handle === null) {
            handle = requestAnimationFrame(tick);
        }
    }
    function tick(now) {
        handle = null;
        sync();
        render(now);
    }
    return {
        start: sync,
        get paused() { return paused && exports === 0; },
        setPaused(value) { paused = value; sync(); },
        hold() {
            exports++;
            sync();
            let released = false;
            return () => {
                if (released) return;
                released = true;
                exports--;
                sync();
            };
        }
    };
}

// Apply the same exposure to every fragment pass and to offscreen exports.
function withBrightness(source) {
    return source.replace('void main() {', 'uniform float uBrightness;\nvoid sceneMain() {')
        + '\nvoid main() { sceneMain(); o.rgb *= uBrightness; }';
}
