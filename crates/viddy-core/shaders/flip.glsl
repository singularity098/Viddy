//!HOOK MAIN
//!BIND HOOKED
//!DESC Viddy flip

vec4 hook() {
    return HOOKED_tex(vec2(FLIP_X, FLIP_Y));
}
