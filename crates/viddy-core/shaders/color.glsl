//!HOOK OUTPUT
//!BIND HOOKED
//!DESC Viddy color temperature and vibrance

// White balance first: each colour a little more or less of. Then vibrance,
// as FFmpeg's filter of that name does it, so that an export without the
// shader looks the same: the duller a colour, the more it gains.
vec4 hook() {
    vec4 c = HOOKED_texOff(vec2(0.0, 0.0));
    vec3 v = c.rgb * vec3(float(GAIN_R), float(GAIN_G), float(GAIN_B));
    float luma = dot(v, vec3(0.212656, 0.715158, 0.072186));
    float sat = max(v.r, max(v.g, v.b)) - min(v.r, min(v.g, v.b));
    float amount = float(VIBRANCE);
    v = mix(vec3(luma), v, 1.0 + amount * (1.0 - sign(amount) * sat));
    return vec4(clamp(v, 0.0, 1.0), c.a);
}
