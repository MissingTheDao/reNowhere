# c2rs call table: FUN name -> (Rust template, parameter C types as the Rust callee takes them, return C type or None).
# Address parameters are 'uint' (u32); the C-side conversion to these types keeps the bits.
{
 'KIND_HANDLER': ('crate::kinds::dispatch(mem, out, sim, {0}, {1})', ['uint', 'uint'], None),
 'F32_INT_MUL': ('crate::helpers::f32_int_mul({0}, {1})', ['int', 'uint'], 'uint'),
 'HOST_PUMP': ('out.pump(mem)', [], 'uint'),
 'HOST_REDRAW': ('out.redraw(mem)', [], None),
 'HOST_TICKS': ('out.ticks(mem)', [], 'uint'),
 'HOST_QUADCULL': ('out.quad_cull(mem)', [], 'int'),   # make_0040fdc0.py: quad back-face cull tests both halves
 'HOST_CULL_GUARD': ('out.cull_guard(mem, {0}, {1})', ['int', 'uint'], 'uint'),   # make_0040fe90 / make_00411b10: widescreen portal / part limits
 'HOST_ARENA_RESET': ('out.arena_reset(mem)', [], None),   # make_004065e0.py / make_00405950.py: the draw-list arena reset (0x4efb8c = 0x4e5e44)
 'HOST_PC_GRADE': ('out.pc_grade(mem)', [], 'int'),   # 0x420d10 / 0x421770: the OpenGL path's colour grading (0x420960) on; PS1 base / PS1 texture colours 0
 'HOST_SCREEN_X': ('out.screen_x(mem)', [], 'int'),   # make_00447d40.py: widescreen actor on-screen x limit
 'HOST_DRAW_DIST': ('out.draw_dist(mem, {0})', ['int'], 'int'),
 'HOST_QUAD_SPLIT': ('out.quad_split(mem)', [], 'uint'),   # render_gen.sh: 0x414b40's quad split flag mask (BBLIT R2')
 'HOST_LEVEL_LOAD': ('out.level_entry(mem)', [], None),   # make_0042e7a0.py: the loader's entry (BBLIT on_levelload: level_gen++)
 'HOST_PART_POOL': ('out.part_pool(mem)', [], None),   # make_0042e7a0.py: before the part pool is cleared (BBLIT M5-AR pool)
 'HOST_ACT_LIMIT': ('out.act_limit(mem, {0}, {1})', ['int', 'int'], 'int'),   # make_00447d40.py: actor activation limit (BBLIT M5-AR)
 'HOST_ACT_LAST': ('out.act_last(mem, {0})', ['int'], 'int'),   # make_00447d40.py: the limit for the sleep timer
 'HOST_PAD_POST': ('out.pad_post(mem)', [], None),   # make_004065e0.py: after the pad parse (BBLIT N1 jump buffer)
 'HOST_FOG_POST': ('out.fog_post(mem)', [], None),   # make_0040cc80.py: engine vertex fog off (BBLIT fog_post)
 'HOST_ROOM_DEPTH': ('out.room_depth(mem)', [], 'int'),   # make_0040fe90.py: extra portal depth (BBLIT P-FT2)
 'HOST_ROOM_MASK': ('out.room_mask(mem)', [], 'int'),     # make_00447d40.py: the room-flag mask for actor sleep   # make_0040cc80.py: widescreen draw distance hook
 'HOST_BEGIN_BUILD': ('{{ out.begin_build(mem); let _ = crate::gen::f_0040ceb0(mem, sim, out, {0}); out.end_build(mem); }}', ['uint'], None),   # make_004065e0 / make_00405950: the 5 frame builds (BBLIT on_begin_build)
 'HOST_SLEEP': ('out.sleep(mem, {0})', ['uint'], None),
 'HOST_QPC': ('out.qpc(mem)', [], None),
 'HOST_FOREGROUND': ('out.foreground(mem)', [], 'uint'),
 'HOST_PUMP_ONLY': ('{{ let _ = out.pump(mem); }}', [], None),
 'HOST_QPC_AT': ('out.qpc_at(mem, {0})', ['uint'], None),
 'HOST_PRESENT': ('out.present(mem)', [], None),
 'HOST_RENDER_RESET': ('out.render_reset(mem)', [], None),
 'HOST_INPUT_POLL': ('out.input_poll(mem)', [], None),
 'HOST_HUD_VIEW': ('out.hud_view(mem)', [], 'uint'),   # 0x408910's view word (widescreen keeps the HUD 4:3-anchored)
 'HOST_BAR_WIDTH': ('out.bar_width(mem)', [], 'uint'),   # 0x44c4b0's letterbox width (widescreen: the whole picture)
 'HOST_CAM_TURN': ('out.cam_turn(mem)', [], 'int'),   # 0x4318f0's camera turn per step (0x26; analog right stick scales it)
 'HOST_CAM_STEP': ('out.cam_step(mem)', [], 'int'),   # BBLIT K2: the analog right stick's yaw step this tick (0 = none)
 'HOST_CAM_TAKE': ('out.cam_take(mem)', [], 'int'),   # the same step, consumed (BBLIT clears cam_step after use)
 'HOST_PRIM_VARIANT': ('out.prim_variant(mem, {0}, {1}, {2}, {3}, {4})', ['int', 'int', 'int', 'int', 'int'], 'int'),   # PS1 preset: a TMD prim's blend mode (make_ps1blend.py)
 'HOST_NODE_BLEND': ('out.node_blend(mem, {0})', ['int'], None),   # PS1 preset: a draw-list node's blend at the flush
 'HOST_TEXT_PTR': ('out.text_ptr(mem, {0}, {1})', ['int', 'int'], 'int'),
 'HOST_VOICE_OFF': ('out.voice_off(mem, {0}, {1})', ['uint', 'uint'], 'int'),
 'HOST_VOICE_IDLE': ('out.voice_idle(mem, {0})', ['uint'], None),   # make_0041edb0.py: a voice in use, not starting / stopping / playing (BBLIT fix_sfx on_idle)
 'HOST_SFX_INIT': ('out.sfx_init(mem)', [], None),   # make_0041da00.py: DirectSound set up again (BBLIT fix_sfx on_init)   # 0x41edb0's key-off state of a positional loop out of earshot (default 2)
 'HOST_KEYNAME': ('out.key_name(mem, {0}, {1}, {2}, {3})', ['int', 'uint', 'uint', 'int'], None),   # 0x44d100: a >D / >J key name in its buffer (playable build: the controller glyph)
 'HOST_GLYPH': ('out.glyph(mem, {0}, {1})', ['uint', 'uint'], 'int'),   # 0x44cfa0: a glyph record about to draw; non-zero = the port drew it
 'HOST_TEXT_FIX': ('out.text_fix(mem, {0}, {1})', ['int', 'int'], 'int'),   # 0x4470e0's re-layout string (default: the table address)   # 0x44e310's string of an id (port ids: the settings menu)
 '00449080': ('out.pad_status(mem)', [], None),
 '0040cc10': ('out.render_40cc10(mem, {0}, {1}, {2})', ['uint', 'uint', 'uint'], None),
 'fpatan': ('crate::helpers::fpatan({0}, {1})', ['double', 'double'], 'double', ('a2m_x87::X80::fpatan({0}, {1}, crate::x87::CW)', ['float10', 'float10'], 'float10')),
 '0044cfa0': ('out.render_text(mem, {0})', ['uint'], None),
 '0041edb0': ('out.sound_update(mem, {0})', ['uint'], None),
 '0041f450': ('out.stream_update(mem)', [], None),
 '0041d5e0': ('out.music_restart(mem)', [], None),
 '0041f510': ('out.stream_pause(mem)', [], None),
 '0041d900': ('out.music_select(mem)', [], None),
 '00405760': ('out.file_open(mem, {0}, {1})', ['uint', 'uint'], 'uint'),
 '00450740': ('out.file_open(mem, {0}, {1})', ['uint', 'uint'], 'uint'),
 '004508f0': ('out.file_read(mem, {0}, {1}, {2}, {3})', ['uint', 'uint', 'uint', 'uint'], 'uint'),
 '004505c0': ('out.file_write(mem, {0}, {1}, {2}, {3})', ['uint', 'uint', 'uint', 'uint'], 'uint'),
 '00450500': ('out.file_close(mem, {0})', ['uint'], 'uint'),
 '00450a30': ('out.file_rewind(mem, {0})', ['uint'], None),
 '00430e60': ('out.level_prepare(mem, {0})', ['uint'], None),
 '00430f80': ('out.level_load(mem, {0})', ['uint'], None),
 '00406ee0': ('out.pacer(mem)', [], None),
 'X87_MIN4': ('crate::helpers::x87_min4({0}, {1}, {2}, {3})', ['double', 'double', 'double', 'double'], 'double'),
 'X87_MAX4': ('crate::helpers::x87_max4({0}, {1}, {2}, {3})', ['double', 'double', 'double', 'double'], 'double'),
 'ROUND': ('crate::gen::c_round({0})', ['double'], 'double'),   # x87 frndint (round to nearest even); (int)/(short) casts of it become fistp (c2rs convert)
 'X87_SQRT_TRUNC': ('crate::helpers::x87_sqrt_trunc({0})', ['int'], 'int'),
 'X87_ADD_SCALED_TRUNC': ('crate::helpers::x87_add_scaled_trunc(mem, {0}, {1})', ['int', 'uint'], 'int'),
 '00450420': ('crate::helpers::c_sprintf1(mem, {0}, {1}, {2})', ['uint', 'uint', 'int'], 'uint'),
 '0041d5f0': ('{{ out.sound_call(mem, 0x41d5f0u32, &[]); }}', [], None),   # 2026-11-24: generated (was a no-op host hook)
 '00409a10': ('out.save_config(mem)', [], None),
 '0041d5c0': ('{{ out.sound_call(mem, 0x41d5c0u32, &[]); }}', [], None),   # 2026-11-24: generated (was a no-op host hook)
 '00402180': ('out.joy_poll(mem, {0}, {1}, {2})', ['uint', 'uint', 'uint'], 'uint'),
 '0041f7f0': ('{{ out.sound_call(mem, 0x41f7f0u32, &[]); }}', [], None),   # 2026-11-24: generated (was a no-op host hook)
 '0041e2b0': ('out.music_update(mem)', [], None),
 '00436b60': ('crate::gen::f_00436b60(mem, sim, out, {0}, {1})', ['int *', 'short'], 'ushort *'),
 '00451530': ('({0}).acos()', ['double'], 'double', ('crate::x87::acos(mem, {0})', ['float10'], 'float10')),   # CRT acos (fpatan/fsqrt); its ST0 argument is visible only in decomp/dec3/004253d0.c (St0Decomp.java); HUD colours
 'FST32': ('((({0}) as f32) as f64)', ['double'], 'double'),   # fstp dword: a float kept in a stack slot is rounded to f32 on every store (prepared inputs, e.g. make_00420d10.py)
 'SQRT': ('({0}).sqrt()', ['double'], 'double'),   # x87 fsqrt: correctly rounded, equal to f64 sqrt at the 53-bit precision control (CW 0x027f)
 '00450e20': ('()', [], None),   # CRT _chkstk / __alloca_probe (stack probe for a large frame): nothing to do in the port (module 4, 0x4124b0)
 '__ftol': ('({{ let x: f64 = {0}; if x.is_nan() || x >= 9.223372036854775807e18 || x < -9.223372036854775808e18 {{ i64::MIN }} else {{ x.trunc() as i64 }} }})', ['double'], 'longlong', ('({0}).to_i64(a2m_x87::Cw(crate::x87::CW.0 | 0x0c00))', ['float10'], 'longlong')),   # CRT __ftol (0x44fd40): fistp qword, truncation; argument from the ST0-aware re-decompile (decomp/dec3)
 '00451310': ('({0}).powf({1})', ['double', 'double'], 'double', ('crate::x87::pow(mem, {0}, {1})', ['float10', 'float10'], 'float10')),   # CRT pow front end (ST1 base, ST0 exponent; RenderDecomp.java); module 4 texture / colour scaling
 'fcos': ('({0}).cos()', ['double'], 'double', ('({0}).fcos(crate::x87::CW)', ['float10'], 'float10')),   # x87 fcos (0x4250f0 HSV -> RGB, HUD colours; f64 cos, not bit-exact: frame-gate tolerance)
 '0042a7d0': ('crate::script::cond(mem, out, {0}, {1})', ['uint', 'uint'], 'uint'),
 '0042c6d0': ('crate::script::act(mem, out, {0}, {1})', ['uint', 'uint'], None),
 '0041f5d0': ('{{ out.sound_call(mem, 0x41f5d0u32, &[{0}]); }}', ['uint'], None),   # 2026-11-24: generated (was a no-op host hook: voices of removed objects never stopped)

 # hand/model ports that read the exe's sin/cos tables (sim.trig) or wrap a verified Rust helper
 '00450810': ('crate::helpers::rand(mem)', [], 'uint'),
 'thunk_00450810': ('crate::helpers::rand(mem)', [], 'uint'),
 '00417010': ('()', [], None),
}
