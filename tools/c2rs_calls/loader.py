# c2rs call table: the level loader's C runtime (module 4 step 2, generated 0x42e7a0; hand-written 2026-11-24).
# Each maps to a host method of OutsideB (sim/src/phase_b.rs); '...' = C varargs as stack words ({va}).
# (2026-11-24) 0x405760 (common.py) / 0x405800 / 0x405820 / 0x405840 / 0x4056c0: the game's one-line file wrappers,
# mapped to the same host methods; 'int' results cast from the trait's u32.
{
    '00458480': ('(out.fd_open(mem, {0}, {1}, ({va}).first().copied().unwrap_or(0)) as i32)', ['uint', 'uint', '...'], 'int'),
    '0044fe80': ('(out.fd_read(mem, {0}, {1}, {2}) as i32)', ['uint', 'uint', 'uint'], 'int'),
    '0044fdc0': ('(out.fd_seek(mem, {0}, {1}, {2}) as i32)', ['uint', 'uint', 'uint'], 'int'),
    '00451230': ('(out.fd_close(mem, {0}) as i32)', ['uint'], 'int'),
    '0044fc30': ('out.heap_alloc(mem, {0})', ['uint'], 'uint'),
    '0044fd70': ('out.heap_free(mem, {0})', ['uint'], None),
    '00450490': ('(out.fmt_sprintf(mem, {0}, {1}, {va}) as i32)', ['uint', 'uint', '...'], 'int'),
    '00450580': ('(out.fmt_fprintf(mem, {0}, {1}, {va}) as i32)', ['uint', 'uint', '...'], 'int'),
    '00451600': ('out.put_slow(mem, {0}, {1})', ['uint', 'uint'], 'uint'),
    '00450ac0': ('out.stream_rewind(mem, {0})', ['uint'], None),
    '00451810': ('out.qsort(mem, {0}, {1}, {2}, {3})', ['uint', 'uint', 'uint', 'uint'], None),
    '00450f40': ('(({0}) * 2f64.powi({1}))', ['double', 'int'], 'double'),   # ldexp(x, exp) (2026-11-24: was taken for strtod; its only caller 0x41d4b0 pushes a double and an exponent)
    '00451e00': ('out.itoa(mem, {0}, {1}, {2})', ['uint', 'uint', 'uint'], 'uint'),
    '00451a90': ('out.mem_move(mem, {0}, {1}, {2})', ['uint', 'uint', 'uint'], 'uint'),
    '_strstr': ('out.str_str(mem, {0}, {1})', ['uint', 'uint'], 'uint'),
    '_strrchr': ('out.str_rchr(mem, {0}, {1})', ['uint', 'uint'], 'uint'),
    '__strcmpi': ('(out.str_cmpi(mem, {0}, {1}) as i32)', ['uint', 'uint'], 'int'),
    'LoadStringA': ('(out.load_string(mem, {0}, {1}, {2}, {3}) as i32)', ['uint', 'uint', 'uint', 'uint'], 'int'),
    '004055d0': ('out.fmt_log(mem, {0}, {va})', ['uint', '...'], None),
    '0041da00': ('out.sound_call(mem, 0x41da00u32, &[])', [], None),
    '0041dd90': ('out.sound_call(mem, 0x41dd90u32, &[])', [], None),
    '0041d890': ('out.sound_call(mem, 0x41d890u32, &[])', [], None),
    '0041d8b0': ('out.sound_call(mem, 0x41d8b0u32, &[{0}])', ['uint'], None),
    '0041de40': ('out.sound_call(mem, 0x41de40u32, &[{0}])', ['uint'], None),
    '0041e030': ('out.sound_call(mem, 0x41e030u32, &[{0}])', ['uint'], None),
    '0041e070': ('out.sound_call(mem, 0x41e070u32, &[{0}])', ['uint'], None),
    '0041e0e0': ('out.sound_call(mem, 0x41e0e0u32, &[{0}, {1}])', ['uint', 'uint'], None),
    '00405640': ('(out.ui_message(mem, {0}, {va}) as i32)', ['uint', '...'], 'int'),
    '00405850': ('out.cd_find(mem)', [], 'uint'),
    '0045b010': ('(out.getch(mem) as i32)', [], 'int'),
    '00405800': ('(out.fd_seek(mem, {0}, {1}, {2}) as i32)', ['uint', 'uint', 'uint'], 'int'),
    '00405820': ('(out.fd_read(mem, {0}, {1}, {2}) as i32)', ['uint', 'uint', 'uint'], 'int'),
    '00405840': ('(out.fd_close(mem, {0}) as i32)', ['uint'], 'int'),
    '004056c0': ('(out.fd_open(mem, {0}, {1} | 0x8000, 0) as i32)', ['uint', 'uint'], 'int'),
    '0041e1e0': ('out.sound_call(mem, 0x41e1e0u32, &[])', [], None),
    '0041e2b0': ('out.sound_call(mem, 0x41e2b0u32, &[])', [], None),
    '0041d900': ('out.sound_call(mem, 0x41d900u32, &[])', [], None),
    '0041d5a0': ('out.sound_call(mem, 0x41d5a0u32, &[])', [], None),
    # native boot (2026-11-24, step4/BOOT_GEN.md): C stdio streams on host FILE structs, the boot's other runtime calls,
    # and the machine probes / Win32 init that stay host-side
    '004501d0': ('(out.file_seek(mem, {0}, {1}, {2}) as i32)', ['uint', 'uint', 'uint'], 'int'),
    '00450270': ('(out.file_tell(mem, {0}) as i32)', ['uint'], 'int'),
    '00450da0': ('out.file_gets(mem, {0}, {1}, {2})', ['uint', 'uint', 'uint'], 'uint'),
    '00450d50': ('(out.str_scanf(mem, {0}, {1}, {va}) as i32)', ['uint', 'uint', '...'], 'int'),
    '004508e0': ('(out.str_atoi(mem, {0}) as i32)', ['uint'], 'int'),
    '00451a50': ('out.fmt_log(mem, {0}, {va})', ['uint', '...'], None),
    '00450e20': ('()', [], None),
    '00450760': ('(out.chdir(mem, {0}) as i32)', ['uint'], 'int'),
    '00402610': ('out.input_init(mem)', [], None),
    '0040e050': ('out.gl_probe(mem)', [], 'uint'),
    '0042a620': ('out.machine_probe(mem)', [], None),
    '00409860': ('out.video_modes(mem)', [], None),
    'GetSystemDefaultLangID': ('out.lang_id(mem)', [], 'uint'),
    'GetCommandLineA': ('out.command_line(mem)', [], 'uint'),
    # Europe v1.0 (tools/edition.py): the default key map 0x409a90 asks OemKeyScan('a') / ('q') for an AZERTY layout
    'OemKeyScan': ('out.oem_key_scan(mem, {0})', ['uint'], 'uint'),
    'thunk_00402610': ('out.input_init(mem)', [], None),
    '0041d5f0': ('out.sound_call(mem, 0x41d5f0u32, &[])', [], None),
    'HOST_QPF_AT': ('out.qpf_at(mem, {0})', ['uint'], None),
    # MSVC 64-bit helpers (0x406190's timer setup): __alldiv(a: i64, b lo, b hi), __allmul(a lo, a hi, b lo, b hi)
    '__alldiv': ('({0}).wrapping_div(((({2} as u64) << 32) | ({1} as u64)) as i64)', ['longlong', 'uint', 'uint'], 'longlong'),
    '__allmul': ('((((({1} as u64) << 32) | ({0} as u64)) as i64).wrapping_mul(((({3} as u64) << 32) | ({2} as u64)) as i64))', ['uint', 'uint', 'uint', 'uint'], 'longlong'),
    '_strncpy': ('out.str_ncpy(mem, {0}, {1}, {2})', ['uint', 'uint', 'uint'], 'uint'),
    'HOST_SCREEN_W': ('out.screen_size(mem, 0)', [], 'uint'),
    'HOST_SCREEN_H': ('out.screen_size(mem, 1)', [], 'uint'),
    'HOST_CD_PATH': ('out.cd_path(mem)', [], None),
    'HOST_WINDOW': ('out.window_init(mem)', [], 'uint'),
    # real-time host (2026-11-24, step4/REALTIME_HOST.md): GetKeyboardState for the generated keyboard reader 0x4028a0
    'HOST_KEYSTATE': ('out.key_state(mem, {0})', ['uint'], 'uint'),
    '00402180': ('out.joy_read(mem, {0}, {1}, {2})', ['uint', 'uint', 'uint'], 'uint'),
    # module 5 music slice (2026-11-24): the stream path's C runtime
    '004511a0': ('({{ let p = out.fd_seek(mem, {0}, 0, 1); let n = out.fd_seek(mem, {0}, 0, 2); out.fd_seek(mem, {0}, p, 0); n as i32 }})', ['uint'], 'int'),   # _filelength(fd): position saved, seek to the end, restored
    '00450420': ('(out.fmt_sprintf(mem, {0}, {1}, {va}) as i32)', ['uint', 'uint', '...'], 'int'),
    'DirectSoundCreate': ('out.ds_create(mem, {0}, {1}, {2})', ['uint', 'uint', 'uint'], 'uint'),
    'STRCMP_SIGN': ('out.str_cmp(mem, {0}, {1})', ['uint', 'uint'], 'int'),
    # "PS1 speech" (2026-11-30): the speech stream calls of 0x41e2b0 (struct 0x5532a0 only, via its reference patch) and its
    # fallback timer's clip-size read go to the host first; a host that does not take them (the default, toggle off, an
    # unverified clip) leaves them to the original functions / the table, unchanged
    'HOST_SPEECH_STOP': ('{{ let s = {0}; if !out.speech_stop(mem, s) {{ crate::gen::f_00401490(mem, sim, out, s as i32) }} }}', ['uint'], None),
    'HOST_SPEECH_OPEN': ('{{ let (s, n, fd, z) = ({0}, {1}, {2}, {3}); match out.speech_open(mem, s, n, fd) {{ Some(r) => r, None => crate::gen::f_004013c0(mem, sim, out, s, n, fd, z) }} }}', ['uint', 'int', 'uint', 'uint'], 'uint'),
    'HOST_SPEECH_PLAY': ('{{ let s = {0}; if !out.speech_play(mem, s) {{ crate::gen::f_004018d0(mem, sim, out, s as i32) }} }}', ['uint'], None),
    'HOST_SPEECH_FILL': ('{{ let (s, a, b) = ({0}, {1}, {2}); match out.speech_fill(mem, s) {{ Some(r) => r, None => crate::gen::f_004014f0(mem, sim, out, s, a, b) }} }}', ['uint', 'int', 'int'], 'uint'),
    'HOST_SPEECH_DONE': ('{{ let s = {0}; match out.speech_done(mem, s) {{ Some(r) => r, None => crate::gen::f_00401930(mem, sim, out, s as i32) }} }}', ['uint'], 'uint'),
    # "English speech" (eu10-gating step 3, advisor 2026-12-01): the speech-side reads of the game's language (+0x10050:
    # the XA name 0x41e1e0, the clip lengths / offsets 0x41e2b0, the voice tables, banks and language chunk 0x42e7a0) ask
    # the host; the default returns +0x10050 itself (the original). Loading screens and level text keep the raw read.
    'HOST_SPEECH_LANG': ('crate::loadio::speech_lang(mem)', [], 'uint'),
    'HOST_SPEECH_LEN': ('{{ let (l, k) = ({0}, {1}); out.speech_len(mem, l, k).unwrap_or_else(|| mem.u32(0x45c338u32.wrapping_add(l.wrapping_mul(0x40).wrapping_add(k).wrapping_mul(4)))) }}', ['uint', 'uint'], 'uint'),
}
