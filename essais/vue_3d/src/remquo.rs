//! Our own `remquo`. On Windows for ARM (x86-64 programs included) the system one leaves the quotient unset when x is 0;
//! Manifold uses it for every sine, so its cylinders came out twisted. Same algorithm as FreeBSD's, exact.

/// Remainder of x / y rounded to the nearest integer (ties to even), and the low bits of that integer with its sign.
pub fn remquo(x: f64, y: f64) -> (f64, i32) {
    let (mut r, b) = (x.abs() % (8.0 * y.abs()), y.abs()); // `%` is exact
    if !r.is_finite() || b == 0.0 || b.is_nan() { return (f64::NAN, 0); }
    if b.is_infinite() { return (x, 0); }
    if 8.0 * b == f64::INFINITY { r = x.abs(); }
    let mut q = 0;
    if r >= 4.0 * b { r -= 4.0 * b; q += 4; }
    if r >= 2.0 * b { r -= 2.0 * b; q += 2; }
    if r > 0.5 * b { r -= b; q += 1; if r >= 0.5 * b { r -= b; q += 1; } }
    (if x.is_sign_negative() { -r } else { r }, if x.is_sign_negative() != y.is_sign_negative() { -(q & 7) } else { q & 7 })
}

/// Found by the linker before the one of Windows.
/// # Safety
/// `quo` must point to an int, as in C.
#[cfg(windows)]
#[unsafe(export_name = "remquo")]
pub unsafe extern "C" fn remquo_c(x: f64, y: f64, quo: *mut i32) -> f64 {
    let (r, q) = remquo(x, y);
    unsafe { *quo = q };
    r
}

/// What the function of Windows answers for (0, 90) when the quotient holds 77 beforehand: 0 if it is sound.
#[cfg(windows)]
pub fn system_answer() -> Option<i32> {
    #[link(name = "kernel32")]
    unsafe extern "system" { fn LoadLibraryA(n: *const u8) -> *mut std::ffi::c_void; fn GetProcAddress(m: *mut std::ffi::c_void, n: *const u8) -> *mut std::ffi::c_void; }
    unsafe {
        let f = GetProcAddress(LoadLibraryA(c"ucrtbase.dll".as_ptr().cast()), c"remquo".as_ptr().cast());
        if f.is_null() { return None; }
        let f: extern "C" fn(f64, f64, *mut i32) -> f64 = std::mem::transmute(f);
        let mut q = 77;
        f(0.0, 90.0, &mut q);
        Some(q)
    }
}

#[cfg(all(test, unix))]
mod tests {
    unsafe extern "C" { #[link_name = "remquo"] fn system(x: f64, y: f64, quo: *mut i32) -> f64; }

    #[test]
    fn same_as_a_sound_system() {
        let mut seed = 1u64;
        let mut random = || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed };
        let half_pi = std::f64::consts::FRAC_PI_2;
        let mut cases: Vec<(f64, f64)> = (-1600..1600).flat_map(|k| [90.0, half_pi].map(|y| (k as f64 * y / 32.0, y))).collect();
        for _ in 0..2_000_000 {
            let x = (random() as f64 / u64::MAX as f64 - 0.5) * 10f64.powi((random() % 24) as i32 - 12);
            cases.push((x, if random() % 2 == 0 { 90.0 } else { half_pi }));
        }
        for (x, y) in cases {
            let mut q = 77;
            let r = unsafe { system(x, y, &mut q) };
            let (r2, q2) = super::remquo(x, y);
            assert!(r == r2 && (q - q2) % 8 == 0, "{x} {y} : {r} {q} / {r2} {q2}");
        }
    }
}
