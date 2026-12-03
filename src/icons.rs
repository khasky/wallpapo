use crate::Rect;

fn project(screen: Rect, icon: Rect) -> Option<Rect> {
    if icon.left >= icon.right
        || icon.top >= icon.bottom
        || icon.left >= screen.right
        || icon.right <= screen.left
        || icon.top >= screen.bottom
        || icon.bottom <= screen.top
    {
        return None;
    }
    // Keep the full rectangle across a seam so the two scenes see the same icon.
    Some(Rect {
        left: icon.left.saturating_sub(screen.left),
        right: icon.right.saturating_sub(screen.left),
        top: icon.top.saturating_sub(screen.top),
        bottom: icon.bottom.saturating_sub(screen.top),
    })
}

/// # Safety
/// For nonzero count, input and output must be disjoint arrays of count rectangles.
#[no_mangle]
pub unsafe extern "system" fn project_icons(
    screen: Rect,
    input: *const Rect,
    output: *mut Rect,
    count: usize,
) -> usize {
    if count == 0 {
        return 0;
    }
    let source = unsafe { std::slice::from_raw_parts(input, count) };
    let mut written = 0;
    for local in source.iter().filter_map(|&icon| project(screen, icon)) {
        unsafe {
            output.add(written).write(local);
        }
        written += 1;
    }
    written
}

#[test]
fn crossing_negative_monitor_seam_preserves_shape_and_order() {
    let screen = Rect {
        left: -1920,
        top: -40,
        right: 0,
        bottom: 1040,
    };
    let seam = Rect {
        left: -24,
        top: 0,
        right: 24,
        bottom: 60,
    };
    let outside = Rect { left: 0, ..seam };
    let inside = Rect {
        left: -1920,
        right: -1800,
        ..seam
    };
    let source = [outside, seam, inside];
    let mut output = [outside; 3];
    let count =
        unsafe { project_icons(screen, source.as_ptr(), output.as_mut_ptr(), source.len()) };
    assert_eq!(count, 2);
    assert_eq!(
        (
            output[0].left,
            output[0].top,
            output[0].right,
            output[0].bottom
        ),
        (1896, 40, 1944, 100)
    );
    assert_eq!(output[1].left, 0);
}
