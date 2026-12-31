//!HOOK OUTPUT
//!BIND HOOKED
//!DESC Viddy crispness after ArtCNN

// ArtCNN draws clean lines, but as soft as the video's: alone it hardly shows.
// This sharpens what it drew at the screen's size: fine detail, and a little of
// what is around it (local contrast). Both work on the brightness only, so
// colours stay, and are held near the range of the pixels around, so edges get
// no halos. Flat parts, where only noise would be found, are left alone.

float luma(vec3 c) { return dot(c, vec3(0.2126, 0.7152, 0.0722)); }

vec4 hook() {
    vec4 c = HOOKED_texOff(vec2(0, 0));
    float y = luma(c.rgb);
    float lo = y, hi = y, near = 0.0, far = 0.0;
    for (int j = -1; j <= 1; j++) {
        for (int i = -1; i <= 1; i++) {
            float s = luma(HOOKED_texOff(vec2(i, j)).rgb);
            lo = min(lo, s);
            hi = max(hi, s);
            near += s;
        }
    }
    for (int k = -1; k <= 1; k += 2) {
        // (Between four pixels each: the mean of 24 around for 8 readings.)
        far += luma(HOOKED_texOff(vec2(float(k) * 2.5, 1.0)).rgb);
        far += luma(HOOKED_texOff(vec2(float(k) * 2.5, -1.0)).rgb);
        far += luma(HOOKED_texOff(vec2(1.0, float(k) * 2.5)).rgb);
        far += luma(HOOKED_texOff(vec2(-1.0, float(k) * 2.5)).rgb);
    }
    near /= 9.0;
    far /= 8.0;
    float there = smoothstep(0.008, 0.04, hi - lo);
    float v = y + there * (1.6 * (y - near) + 0.45 * (y - far));
    float room = (hi - lo) * 0.2;
    v = clamp(v, max(lo - room, 0.0), min(hi + room, 1.0));
    return vec4(clamp(c.rgb + (v - y), 0.0, 1.0), c.a);
}
