//!HOOK MAIN
//!BIND HOOKED
//!DESC Viddy sharpen

// Unsharp masking, held to the range of the pixels around (and a little past
// it), so edges get crisper without bright and dark halos.
vec4 hook() {
    vec4 c = HOOKED_texOff(vec2(0, 0));
    vec3 lo = c.rgb, hi = c.rgb, sum = vec3(0.0);
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            vec3 s = HOOKED_texOff(vec2(x, y)).rgb;
            lo = min(lo, s);
            hi = max(hi, s);
            sum += s;
        }
    }
    vec3 room = (hi - lo) * 0.18;
    vec3 v = c.rgb + (c.rgb - sum / 9.0) * float(AMOUNT);
    return vec4(clamp(v, lo - room, hi + room), c.a);
}
