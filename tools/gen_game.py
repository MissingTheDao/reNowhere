#!/usr/bin/env python3
"""gen_game.py: generates the game code (sim/src/gen, render/src/gen_render.rs, gen_loader.rs) from the Ghidra decompile of
the player's own exe (option C). Replaces c2rs_gen.sh / render_gen.sh / loader_gen.sh: the same c2rs runs in the same order,
with every hand-made input rebuilt from a reference patch (tools/refpatch.py, tools/refpatches) instead of a fixer script.
Layout (as the bash scripts): run in port4; the decompile in ../decomp (dec2, dec3, dec5, globaltypes.tsv,
scripts/gl_protos.txt), the exe at ../run/game/bin/bugs.exe (or --exe). Tables below: one c2rs run per row, in output
order: (input, extra c2rs options); input = c2rs_in/<a> (tools/c2rs_in, patched) or decN[/fixed]/<a> (../decomp);
'$VAR' = the environment variable (default 0). Hand-written tooling (tables generated from a logged run, 2026-11-27).
Usage: gen_game.py [--exe EXE] [--only sim|render|loader ...] [--no-patch]"""
import argparse, glob, os, re, subprocess, sys

SIM_GEN = '0044bb50,00438970,004455e0,0044ba00,0044b4f0,004079e0,00407c30,00407da0,00407f00,0043f460,00445500,0043f480,0043f4b0,0043f4c0,0044e400,004489f0,00448aa0,004491c0,004478e0,00437650,00411330,00411350,00408c40,00408df0,00408e10,00408f40,00408f50,00431160,00432fe0,0043a310,0043a7b0,0044bec0,0043a880,004376b0,0044be90,00409990,00440120,00436de0,00436ff0,004371f0,00437390,00437b90,004384a0,00437f40,00434230,00433500,00434b00,004373f0,00408bd0,00408cf0,00408d20,00408d50,00433190,00433380,00434740,00434840,00437d90,00437ab0,0043a250,00407890,004081c0,00408b00,00408260,00408ba0,00407970,00436c20,00436b60,00434cd0,004393e0,0044e310,0044d100,0044ccd0,0044cc80,00449b90,00448920,00402250,00403260,00403210,0043eee0,00448980,0040ce30,004470e0,0043f430,0043f520,00434990,00447490,0044acc0,0044ab70,0044a9a0,00449c00,00408a20,0044a800,0044a710,0044a580,00445a60,00446990,004452a0,00438770,00438830,004318f0,00431770,004313a0,004312c0,00407a10,0040ceb0,00408640,004082f0,0040a530,00408690,004065e0,00447d40,00447b80,00449d80,0044bef0,00407190,004076f0,004074f0,0042e5e0,00449d60,004471c0,004445e0,00444b50,00406ee0,00405950,0044c4b0,0044cb90,00411b10,00416e00,00416b80,0040fdc0,0040cc80,0044c270,0040fe90,0040a050,004088b0,004088f0,0044c170,00438280,004375d0,0044c070,0040a150,00411ad0,0040d3e0,0040f150,0040fc00,0040d520,0040efb0,0040fa90,0044b370,00408910,0040a1f0,00407930,0043efc0,0043f490,00446d10,00407af0,004488d0,00408a60,00408120,00408490,004079c0,00437510,004376f0,004377a0,004379b0,00448d40,0041deb0,00407b90,00447a50,00408100,00407a50,00408060,00407a30,004078d0'
SIM_FNS = [
    ('c2rs_in/004393e0', ['--global', '0x004b2368=short']),
    ('c2rs_in/00434cd0', []),
    ('c2rs_in/00440120', ['--global', '0x004efac0=short *', '--global', '0x004b2384=short', '--global', '_0x004b2384=int', '--trace', '$C2RS_TRACE']),
    ('dec2/00437f40', ['--global', '0x004b3248=ushort *']),
    ('c2rs_in/00433500', []),
    ('c2rs_in/0044d100', ['--global', '0x004b2170=int *', '--global', '0x004ae3a8=byte', '--global', '0x004ae3d8=byte']),
    ('dec2/00403260', ['--global', '0x009ca740_2=ushort']),
    ('dec2/00446990', ['--global', '0x004efac0=int *']),
    ('c2rs_in/004318f0', ['--global', '0x004b39c8=ushort *', '--global', '0x004efac0=short *']),
    ('c2rs_in/0040ceb0', []),
    ('c2rs_in/00408910', []),
    ('c2rs_in/00447d40', ['--global', '0x004efac0=int *', '--trace', '$C2RS_TRACE447']),
    ('c2rs_in/004455e0', ['--global', '0x004efac0=int *']),
    ('c2rs_in/0044bef0', ['--global', '_0x00467740=uint']),
    # (advisor 2026-12-16, Stage B option B, P3-1) the 2-byte name of 0x4b2368: the asm increments a WORD (inc WORD at
    # 0x4067e7/0x406b67/0x406e72/0x406ec2, site facts width 2); the decompile's 4-byte name of it stays int
    ('c2rs_in/004065e0', ['--global', '0x004b2368=ushort']),
    ('c2rs_in/00406ee0', []),
    ('c2rs_in/00405950', []),
    ('c2rs_in/0040fe90', ['--global', '0x007c6240=int', '--f32vars', 'fVar1,fVar4']),   # lint: allow (variable type hint)
    ('c2rs_in/0044c170', []),
    ('c2rs_in/00438280', []),
    ('c2rs_in/0040efb0', ['--f32vars', 'fVar2,fVar3']),   # lint: allow (variable type hint)
    ('c2rs_in/00411350', ['--f32vars', 'fVar3,fVar4']),   # lint: allow (variable type hint)
    ('c2rs_in/004478e0', ['--global', '0x004b3740=undefined4 *']),
    ('c2rs_in/0040a1f0', ['--global', '0x004efac0=short *']),
    ('dec2/0043efc0', ['--global', '0x004efac0=int *']),
    ('dec2/0043f490', []),
    ('dec2/00446d10', ['--global', '0x004efac0=int']),
    ('dec2/00407af0', []),
    ('dec2/004488d0', []),
    ('c2rs_in/0044c4b0', ['--global', '0x004efac0=int']),
    ('dec2/00407190', ['--global', '0x0052fd00=int']),
    ('dec2/004445e0', ['--global', '0x004b3724=int *', '--global', '0x004efac0=int *']),
    ('dec2/00444b50', ['--global', '0x004efac0=int *']),
    ('dec2/0043f520', ['--global', '0x004efac0=int *']),
    ('dec2/00445a60', ['--global', '0x004efac0=int']),
    ('c2rs_in/0044e400', []),
    ('c2rs_in/0044bb50', ['--global', '0x004efac0=short *']),
    ('c2rs_in/004489f0', []),
    ('dec2/00448aa0', []),
    ('c2rs_in/004491c0', ['--global', '0x004b31c1=uint', '--global', '0x004b249c=ushort *']),
    # (advisor 2026-12-19, the player path) the P3 width fix of 70fcb70 from rows instead of the local width facts: the 2-byte
    # names of 0x4b39fe / 0x4b2384 read as i16 (movsx word reads), and the word store at 0x43ae36 (refpatch: that store alone
    # goes by the alias DAT_004b39fe_0, offset 0) as u16; the dword read of 0x4b39fe stays i32
    ('c2rs_in/0043a880', ['--global', '0x004b39fe=short', '--global', '0x004b2384=short', '--global', '0x004b39fe_0=ushort', '--global', '0x004b3bc4=short *', '--global', '0x004b3248=ushort *', '--global', '0x004b3c20=short', '--global', '0x004b3bf4=short', '--global', '0x004b3bfc=short', '--global', '0x004efac0=short *', '--trace', '1']),
    ('dec2/0044ba00', []),
    ('dec2/0044b4f0', []),
    ('dec2/004079e0', []),
    ('dec2/00407c30', []),
    ('dec2/00407da0', []),
    ('dec2/00407f00', []),
    ('dec2/0043f460', []),
    ('dec2/00445500', []),
    ('dec2/0043f480', []),
    ('dec2/0043f4b0', []),
    ('dec2/0043f4c0', []),
    ('dec2/00436c20', []),
    ('dec2/00436b60', []),
    ('dec2/00436de0', []),
    ('dec2/00436ff0', []),
    ('dec2/004371f0', []),
    ('dec2/00437390', []),
    ('dec2/00437b90', []),
    ('dec2/004384a0', []),
    ('dec2/00434230', []),
    ('dec2/00434b00', []),
    ('dec2/004373f0', []),
    ('dec2/00408bd0', []),
    ('dec2/00408cf0', []),
    ('dec2/00408d20', []),
    ('dec2/00408d50', []),
    ('dec2/00433190', []),
    ('dec2/00433380', []),
    ('dec2/00434740', []),
    ('dec2/00434840', []),
    ('dec2/00437d90', []),
    ('dec2/00437ab0', []),
    ('dec2/0043a250', []),
    ('dec2/00407890', []),
    ('dec2/004081c0', ['--trace', '1']),
    ('dec2/00408b00', []),
    ('dec2/00408260', ['--trace', '1']),
    ('dec2/00408ba0', []),
    ('dec2/00407970', []),
    ('dec2/004376b0', []),
    ('dec2/0044be90', []),
    ('dec2/00409990', []),
    ('dec2/00408c40', []),
    ('dec2/00408df0', []),
    ('dec2/00408e10', []),
    ('dec2/00408f40', []),
    ('dec2/00408f50', []),
    ('dec2/00431160', []),
    ('dec2/00432fe0', []),
    ('dec2/0043a310', []),
    ('dec2/0043a7b0', []),
    ('dec2/0044bec0', []),
    ('c2rs_in/0044e310', []),
    ('dec2/0044ccd0', []),
    ('dec2/0044cc80', []),
    ('dec2/00449b90', []),
    ('dec2/00448920', []),
    ('dec2/00402250', []),
    ('dec2/00403210', []),
    ('c2rs_in/0040f150', ['--f32vars', 'fVar1,fsum']),   # lint: allow (variable type hint); x87 parity: X and the screen-x sums are f32 spills
    ('dec2/0040fc00', []),
    ('dec2/0040d520', []),
    ('c2rs_in/0040fa90', ['--f32vars', 'fVar1,fVar2,fVar3']),   # lint: allow (variable type hint)
    ('dec2/00407930', []),
    ('dec2/0044b370', []),
    ('dec2/0044cb90', []),
    ('c2rs_in/00411b10', []),
    ('dec2/00416e00', []),
    ('dec2/00416b80', []),
    ('c2rs_in/0040fdc0', ['--nanclass', '6=T']),   # the second half's cull test (reference patch) as the first half's (3)
    ('c2rs_in/0040cc80', []),
    ('dec2/0044c270', ['--global', '0x004b3460=short']),
    ('dec2/0040a050', []),
    ('dec2/004088b0', []),
    ('dec2/004088f0', []),
    ('dec2/004375d0', []),
    ('dec2/0044c070', []),
    ('dec2/0040a150', []),
    ('dec2/00411ad0', []),
    ('dec2/0040d3e0', []),
    ('dec2/00447b80', []),
    ('dec2/00449d80', []),
    ('dec2/004076f0', []),
    ('dec2/004074f0', []),
    ('dec2/0042e5e0', []),
    ('dec2/00449d60', []),
    ('dec2/004471c0', []),
    ('dec2/00431770', []),
    ('dec2/004313a0', []),
    ('dec2/004312c0', []),
    ('dec2/00407a10', []),
    ('dec2/00408640', []),
    ('dec2/004082f0', []),
    ('dec2/0040a530', []),
    ('dec2/00408690', []),
    ('dec2/00411330', []),
    ('dec2/00437650', []),
    ('dec2/0043eee0', []),
    ('dec2/00448980', []),
    ('dec2/0040ce30', []),
    ('c2rs_in/004470e0', []),
    ('dec2/0043f430', []),
    ('dec2/00434990', []),
    ('dec2/00447490', []),
    ('dec2/0044acc0', []),
    ('dec2/0044ab70', []),
    ('dec2/0044a9a0', []),
    ('dec2/00449c00', []),
    ('dec2/00408a20', []),
    ('dec2/0044a800', []),
    ('dec2/0044a710', []),
    ('dec2/0044a580', []),
    ('dec2/004452a0', []),
    ('dec2/00438770', []),
    ('dec2/00438830', []),
    ('dec2/00438970', []),
    ('ECHO', ['pub mod selftest;', 'pub mod script;']),
    ('dec2/00408a60', []),
    ('dec2/00408120', []),
    ('dec2/00408490', []),
    ('dec2/004079c0', []),
    ('dec2/00437510', []),
    ('dec2/004376f0', []),
    ('dec2/004377a0', []),
    ('dec2/004379b0', []),
    ('dec2/00448d40', ['--global', '0x004b3740=undefined4 *', '--global', '0x004b24a0=undefined4 *']),
    ('dec2/0041deb0', []),
    ('dec2/00407b90', []),
    ('dec2/00447a50', ['--global', '0x004b3740=undefined4 *', '--global', '0x004b324c=int *']),
    ('dec2/00408100', []),
    ('dec2/00407a50', []),
    ('dec2/00408060', []),
    ('dec2/00407a30', []),
    ('dec2/004078d0', []),
]
RENDER_GEN = '00423eb0,004247a0,0040d1a0,00422050,004124b0,0040a6c0,0040b980,0040be10,0040c5e0,0040c850,0040cc10,0040d440,0040d910,00414590,00414b40,004250f0,004253d0,0044cfa0,00408a50,0040b130,0041f800,00413be0,00413a20,00413f00,00413b40,00413e40,0040f8f0,0040f510,0040daf0,00422a40,00423490,004238e0,0040cda0,00421770,00421c70,00420b20,00420960,00420d10,00421f50,00424ef0'
RENDER_FNS = [
    ('dec3/fixed/00423eb0', []),
    ('dec2/004247a0', []),
    ('dec3/fixed/0040d1a0', []),
    ('dec3/00422050', []),
    ('dec3/fixed/004124b0', []),
    ('dec3/fixed/0040a6c0', []),
    ('dec3/fixed/0040b980', []),
    ('dec3/fixed/0040be10', []),
    ('dec2/0040c5e0', []),
    ('dec2/0040c850', []),
    ('dec2/0040cc10', []),
    ('dec2/0040d440', []),
    ('dec3/0040d910', ['--localtypes', 'local_28=double,local_20=double,local_30=double']),   # lint: allow (variable type hint)
    ('dec3/fixed/00414590', []),
    ('dec3/fixed/00414b40', []),
    ('dec2/004250f0', []),
    ('dec3/004253d0', []),
    ('c2rs_in/0044cfa0', []),   # HOST_GLYPH: the port's controller glyphs
    ('dec2/00408a50', []),
    ('dec3/fixed/0040b130', []),
    ('dec2/0041f800', []),
    ('dec3/00413be0', []),
    ('dec2/00413a20', []),
    ('dec3/00413f00', []),
    ('dec2/00413b40', []),
    ('dec3/00413e40', []),
    ('c2rs_in/0040f8f0', ['--global', '0x007bd960=int', '--f32vars', 'fVar4,fVar5,fVar6']),   # lint: allow (variable type hint); finding 16: the vertex-skip flag is the field's bits; x87 parity: f32 locals
    ('c2rs_in/0040f510', ['--global', '0x007bd960=int', '--f32vars', 'fVar2,fVar3,pa,pb,pc,zs']),   # lint: allow (variable type hint); x87 parity: f32 spill slots
    ('dec3/0040daf0', []),
    ('dec3/00422a40', []),
    ('dec3/00423490', []),
    ('dec3/004238e0', []),
    ('dec3/0040cda0', []),
    ('c2rs_in/00421770', []),   # HOST_PC_GRADE
    ('dec3/00421c70', []),
    ('dec3/00420b20', []),
    ('dec3/00420960', []),
    ('c2rs_in/00420d10', []),   # make_00420d10.py (f32 sample slots, HOST_PC_GRADE)
    ('dec3/00421f50', []),
    ('dec3/fixed/00424ef0', []),
]
LOADER_GEN = '00423eb0,004247a0,0040d1a0,00422050,004124b0,0040a6c0,0040b980,0040be10,0040c5e0,0040c850,0040cc10,0040d440,0040d910,00414590,00414b40,004250f0,004253d0,0044cfa0,00408a50,0040b130,0041f800,00413be0,00413a20,00413f00,00413b40,00413e40,0040f8f0,0040f510,0040daf0,00422a40,00423490,004238e0,0040cda0,00421770,00421c70,00420b20,00420960,00420d10,00421f50,00424ef0,00407a50,00408060,00408100,0040cd60,00417010,004229a0,00423bd0,00424840,00424a10,00424f40,00425590,004259e0,00425b50,004267a0,00426900,00426a90,00426e90,00427060,004271b0,004274b0,00427660,00427930,00427ad0,00427d40,00427dd0,004280f0,00428410,004285c0,004286c0,00428750,004287c0,00428af0,00428e10,00428f80,0042e3a0,0042e440,0042e5d0,0042e600,0042e7a0,00430ff0,00448800,00448850,00448890,00448950,00448b20,00448bd0,00448ea0,00425f10,00425d60,00425d30,00430e60,00430f80,004474b0,00434c30,00423b30,00448fa0,00406190,00409e30,00409cc0,00408f70,00424c60,00409990,00409f60,00409520,00430f30,0042e370,004477a0,004478b0,00448eb0,00413990,0040cd20,00423a30,00423a60,00450800,00409a90,004025b0,0041d620,00402ff0,00402fe0,00405951,004023e0,00402290,004028a0,00403010,004491c1,0040cbd0,0041d5a0,0041d890,0041d8b0,0041dd90,0041de40,0041e030,0041e070,0041e2b0,0041f450,0041f510,004013c0,00401490,004014f0,004018d0,00401910,00401930,004019a0,00401af0,00401be0,00401e10,0041d630,0041da00,00401000,00401330,0041d900,0041d5e0,0041e1e0,0041edb0,0041f620,0041e0e0,0041d4b0,0041e630,0041e750,0041e950,0041f5d0,0041d5f0,0041d5c0,0041f7f0,0044bb50,00438970,004455e0,0044ba00,0044b4f0,004079e0,00407c30,00407da0,00407f00,0043f460,00445500,0043f480,0043f4b0,0043f4c0,0044e400,004489f0,00448aa0,004491c0,004478e0,00437650,00411330,00411350,00408c40,00408df0,00408e10,00408f40,00408f50,00431160,00432fe0,0043a310,0043a7b0,0044bec0,0043a880,004376b0,0044be90,00409990,00440120,00436de0,00436ff0,004371f0,00437390,00437b90,004384a0,00437f40,00434230,00433500,00434b00,004373f0,00408bd0,00408cf0,00408d20,00408d50,00433190,00433380,00434740,00434840,00437d90,00437ab0,0043a250,00407890,004081c0,00408b00,00408260,00408ba0,00407970,00436c20,00436b60,00434cd0,004393e0,0044e310,0044d100,0044ccd0,0044cc80,00449b90,00448920,00402250,00403260,00403210,0043eee0,00448980,0040ce30,004470e0,0043f430,0043f520,00434990,00447490,0044acc0,0044ab70,0044a9a0,00449c00,00408a20,0044a800,0044a710,0044a580,00445a60,00446990,004452a0,00438770,00438830,004318f0,00431770,004313a0,004312c0,00407a10,0040ceb0,00408640,004082f0,0040a530,00408690,004065e0,00447d40,00447b80,00449d80,0044bef0,00407190,004076f0,004074f0,0042e5e0,00449d60,004471c0,004445e0,00444b50,00406ee0,00405950,0044c4b0,0044cb90,00411b10,00416e00,00416b80,0040fdc0,0040cc80,0044c270,0040fe90,0040a050,004088b0,004088f0,0044c170,00438280,004375d0,0044c070,0040a150,00411ad0,0040d3e0,0040f150,0040fc00,0040d520,0040efb0,0040fa90,0044b370,00408910,0040a1f0,00407930,0043efc0,0043f490,00446d10,00407af0,004488d0,00408a60,00408120,00408490,004079c0,00437510,004376f0,004377a0,004379b0,00448d40,0041deb0,00407b90,00447a50,00408100,00407a50,00408060,00407a30,004078d0,00449080'
LOADER_FNS = [
    ('dec5/00407a50', []),
    ('dec5/00408060', []),
    ('dec5/00408100', []),
    ('dec5/0040cd60', []),
    ('dec5/00417010', []),
    ('dec2/00449080', []),   # pad status / actuators (2026-12-05, parity L01A 0x4b3242): generated for the render host's pad_status
    ('dec5/004229a0', []),
    ('dec5/fixed/00423bd0', []),
    ('dec5/00424840', []),
    ('dec5/00424a10', []),
    ('dec5/00424f40', []),
    ('dec5/00425590', []),
    ('dec5/004259e0', []),
    ('dec5/00425b50', []),
    ('dec5/004267a0', []),
    ('dec5/00426900', []),
    ('dec5/00426a90', []),
    ('dec5/00426e90', []),
    ('dec5/00427060', []),
    ('dec5/004271b0', []),
    ('dec5/004274b0', []),
    ('dec5/00427660', []),
    ('dec5/00427930', []),
    ('dec5/00427ad0', []),
    ('dec5/00427d40', []),
    ('dec5/00427dd0', []),
    ('dec5/004280f0', []),
    ('dec5/00428410', []),
    ('dec5/004285c0', []),
    ('dec5/004286c0', []),
    ('dec5/00428750', []),
    ('dec5/004287c0', []),
    ('dec5/fixed/00428af0', []),
    ('dec5/00428e10', []),
    ('dec5/00428f80', []),
    ('dec5/0042e3a0', []),
    ('dec5/0042e440', []),
    ('dec5/0042e5d0', []),
    ('dec5/0042e600', []),
    ('dec5/fixed/0042e7a0', []),
    ('dec5/00430ff0', []),
    ('dec5/00448800', []),
    ('dec5/00448850', []),
    ('dec5/00448890', []),
    ('dec5/00448950', []),
    ('dec5/00448b20', []),
    ('dec5/fixed/00448bd0', []),
    ('dec5/00448ea0', []),
    ('dec5/00425f10', []),
    ('dec5/00425d60', []),
    ('dec5/00425d30', []),
    ('dec5/00430e60', []),
    ('dec5/00430f80', []),
    # (advisor 2026-12-16, Stage B option B, P3-2) 0x4b39b0 is a WORD here (mov WORD at 0x447559, site facts width 2); an
    # int store also zeroed the Jump press-window counter 0x4b39b2
    ('dec5/004474b0', ['--global', '0x004b39b0=ushort']),
    ('dec5/00434c30', []),
    ('dec5/00423b30', []),
    ('dec5/00448fa0', []),
    ('dec5/fixed/00406190', []),
    ('dec5/00409e30', []),
    ('dec5/00409cc0', []),
    ('dec5/00408f70', []),
    ('dec5/00424c60', []),
    ('dec5/00409990', []),
    ('dec5/00409f60', []),
    ('dec5/00409520', []),
    ('dec5/00430f30', []),
    ('dec5/0042e370', []),
    ('dec5/004477a0', []),
    ('dec5/004478b0', []),
    ('dec5/00448eb0', []),
    ('dec5/00413990', []),
    ('dec5/0040cd20', []),
    ('dec5/00423a30', []),
    ('dec5/00423a60', []),
    ('dec5/00450800', []),
    ('dec5/00409a90', []),
    ('dec5/004025b0', []),
    ('dec5/0041d620', []),
    ('dec5/00402ff0', []),
    ('dec5/00402fe0', []),
    ('dec5/00405951', []),
    ('dec5/004023e0', []),
    ('dec5/00402290', []),
    ('dec5/fixed/004028a0', []),
    ('dec5/00403010', []),
    ('dec5/004491c1', []),
    ('dec5/0040cbd0', []),
    ('dec5/0041d5a0', []),
    ('dec5/0041d890', []),
    ('dec5/0041d8b0', []),
    ('dec5/0041dd90', []),
    ('dec5/0041de40', []),
    ('dec5/0041e030', []),
    ('dec5/0041e070', []),
    ('dec5/fixed/0041e2b0', []),
    ('dec5/0041f450', []),
    ('dec5/0041f510', []),
    ('dec5/004013c0', []),
    ('dec5/00401490', []),
    ('dec5/004014f0', []),
    ('dec5/004018d0', []),
    ('dec5/00401910', []),
    ('dec5/00401930', []),
    ('dec5/004019a0', []),
    ('dec5/00401af0', []),
    ('dec5/00401be0', []),
    ('dec5/00401e10', []),
    ('dec5/0041d630', []),
    ('dec5/fixed/0041da00', ['--global', '0x004b1cec=int']),   # Ghidra types it `undefined4` or `undefined4 *` by machine (N150 c6)
    ('dec5/00401000', []),
    ('dec5/00401330', []),
    ('dec5/0041d900', []),
    ('dec5/0041d5e0', []),
    ('dec5/fixed/0041e1e0', []),   # the speech language via the host (English speech)
    ('dec5/fixed/0041edb0', []),
    ('dec5/0041f620', []),
    ('dec5/0041e0e0', []),
    ('dec5/0041d4b0', []),
    ('dec5/0041e630', []),
    ('dec5/0041e750', []),
    # (perf04 2026-12-17, sub-piece desk check; advisor: fact-backed row) the AIFF parser's five 16-bit locals are signed in the
    # original: movsx at 0x41eaa9 (MARK id, local_186), 0x41eb83 (COMM channels, local_188), 0x41ebcd (COMM sample size,
    # local_18c), 0x41ec64 / 0x41ec7c (INST sustain loop begin / end ids, local_18a / local_18e); the decompile's undefined2
    # read them zero-extended. Same results for values below 0x8000 (every value in the game's 6665 AIFF forms)
    ('dec5/fixed/0041e950', ['--localtypes', 'local_186=short,local_188=short,local_18a=short,local_18c=short,local_18e=short']),
    ('dec5/0041f5d0', []),
    ('dec5/0041d5f0', []),
    ('dec5/0041d5c0', []),
    ('dec5/0041f7f0', []),
]

# the render / loader functions whose callee signatures c2rs takes from the re-decompile (C2RS_DEC3_FNS)
RENDER_DEC3 = '0040d1a0 00422050 004124b0 0040d910 0044cfa0 00413be0 00413f00 00413e40 0040daf0 004253d0 0040b130 00422a40 00423490 004238e0 0040cda0 00421770 00421c70 00420b20 00420960 00420d10 00421f50 00424ef0'

# finding 19 (x87 adoption, DM go 2026-12-07): functions translated with c2rs --x87-ext, their float10 values kept at 80
# bits (a2m_x87::X80) under the program's control word, the CRT helpers acos / pow translated from the player's exe
# (tools/x87gen.py -> render/src/x87gen.rs). Per row: the input that replaces the table's (a reference patch of findings 20
# and 21, or the same input) and the extra c2rs options. --narrow-casts / --x87-casts: the allowed cast ordinals from the
# site check (a2m narrowcheck.py --x87 over FloatCastSites rows; '' = none of the function's casts is a store-and-reload);
# --localtypes: the CRT helper's ST0 result kept at 80 bits. `--x87 0` generates exactly as before the adoption (identity
# check). Hand-written (the local model was down).
X87_EXT = ['--x87-ext', '1', '--narrow-casts', '']
X87_ROWS = {
    'dec2/004250f0': ('dec2/004250f0', X87_EXT + ['--x87-casts', '1,3']),   # casts 1 and 3: fst m64 + reload
    'dec3/004253d0': ('dec3/004253d0', X87_EXT + ['--x87-casts', '', '--localtypes', 'dVar2=float10']),   # lint: allow (variable type hint)
    'dec3/00422a40': ('dec3/00422a40', X87_EXT + ['--x87-casts', '', '--localtypes', 'dVar22=float10']),   # lint: allow (variable type hint)
    'dec3/00423490': ('dec3/00423490', X87_EXT + ['--x87-casts', '', '--localtypes', 'dVar9=float10']),   # lint: allow (variable type hint)
    'c2rs_in/00420d10': ('c2rs_in/00420d10', X87_EXT + ['--x87-casts', '', '--localtypes', 'dVar21=float10']),   # lint: allow (variable type hint)
    # finding 20: the constant the original keeps on the x87 stack across __ftol (reference patch)
    'dec5/00425590': ('dec5/fixed/00425590', X87_EXT + ['--x87-casts', '', '--localtypes', 'dVar15=float10']),   # lint: allow (variable type hint)
    'dec5/00426a90': ('dec5/00426a90', X87_EXT + ['--x87-casts', '', '--localtypes', 'dVar11=float10,dVar12=float10']),   # lint: allow (variable type hint)
    'dec5/fixed/0041edb0': ('dec5/fixed/0041edb0', X87_EXT + ['--x87-casts', '', '--localtypes', 'dVar17=float10']),   # lint: allow (variable type hint)
    # finding 21: the music-stream refill's restart flag, unwritten in its two recursive wrap calls, read as nonzero there
    # as the original's stack slot practically always is (reference patch; not an x87 function)
    'dec5/004014f0': ('dec5/fixed/004014f0', []),
}
X87 = True   # --x87 0: off


def x87_rows(tbl):
    """a function table with the x87 rows applied (X87_ROWS) when the x87 generation is on"""
    if not X87:
        return tbl
    return [(X87_ROWS[s][0], o + X87_ROWS[s][1]) if s in X87_ROWS else (s, o) for s, o in tbl]


def gen_x87(exe, table):
    """render/src/x87gen.rs: the CRT x87 helpers translated from the player's own exe (tools/x87gen.py over the edition's
    helper table, x87_table); with --x87 0 the file is not part of the generation. Anything x87gen cannot do (no exe, a
    helper hash that differs, an instruction outside its decoder) stops the generation: there is no fallback"""
    out = 'render/src/x87gen.rs'
    if not X87:
        if os.path.exists(out):
            os.remove(out)
        return
    if os.path.exists(out):
        os.remove(out)   # a failed run must not leave an earlier edition's module behind
    r = subprocess.run([PY, 'tools/x87gen.py', exe, table, '-o', out], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    if r.returncode:
        sys.exit('x87 generation stopped (tools/x87gen.py exit %d, table %s):\n%s' % (
            r.returncode, table, '\n'.join(l for l in r.stdout.strip().split('\n') if not l.startswith('entry '))))
    print('%s: %s' % (out, ', '.join(l.split(':')[0] for l in r.stdout.split('\n') if l.startswith('entry '))))


def x87_table(ed, sha, override):
    """the edition's x87 helper table: tools/editions/x87helpers.<edition>.tsv, keyed to the edition's exe hash (its first
    line), or the given override (--x87-helpers / $RENOWHERE_X87_HELPERS); stops when there is none or the key differs"""
    if override:
        if not os.path.isfile(override):
            sys.exit('x87 generation: helper table %s not found' % override)
        return os.path.abspath(override)
    p = os.path.abspath('tools/editions/x87helpers.%s.tsv' % ed)
    if not os.path.isfile(p):
        sys.exit('x87 generation: no helper table for the edition %s (%s)' % (ed, p))
    with open(p) as f:
        head = f.readline()
    if sha not in head:
        sys.exit('x87 generation: %s is not keyed to the %s executable' % (p, ed))
    return p


PY = sys.executable
DEC = os.environ.get('RENOWHERE_DECOMP', '../decomp')   # build_game.py: the decompile in its cache


# (DM 2026-12-10, P3) site facts v6 width: RENOWHERE_WIDTH_FACTS=<facts file> adds --width-facts to the row of
# c2rs_in/0043a880 only, with --width-base its dec2 text (the narrow line-preserving carry, that input only); unset: no change
WIDTH_FNS = {'c2rs_in/0043a880.c': 'dec2/0043a880.c'}


def c2rs(args, env=None):
    """One c2rs run; returns its stdout (bytes). stderr passes through; a failure stops the build."""
    wf = os.environ.get('RENOWHERE_WIDTH_FACTS')
    if wf and args and any(args[0].endswith(k) for k in WIDTH_FNS):
        base = [v for k, v in WIDTH_FNS.items() if args[0].endswith(k)][0]
        row = [l.rstrip('\n') for l in open('tools/refpatches/MANIFEST.tsv') if l.split('\t')[-1].strip() == base]
        args = args + ['--width-facts', wf, '--width-base', DEC + '/' + base, '--width-base-row', row[0] if len(row) == 1 else 'NOT FOUND']
    return subprocess.run([PY, 'tools/c2rs.py'] + args, stdout=subprocess.PIPE, check=True, env=env).stdout


JOBS = os.cpu_count() or 1


def c2rs_many(calls):
    """Independent c2rs runs in parallel (c2rs writes no files); outputs in call order."""
    from concurrent.futures import ThreadPoolExecutor
    with ThreadPoolExecutor(max_workers=JOBS) as ex:
        return list(ex.map(lambda c: c2rs(*c), calls))


def opts(o):
    return [os.environ.get(x[1:], '0') if x.startswith('$') else x for x in o]


def src_path(s):
    return 'tools/' + s + '.c' if s.startswith('c2rs_in/') else DEC + '/' + s + '.c'


def nan_args(s):
    """--nan / --nanbase for an input (review 2026-11-30 D2): the NaN-kept decompile of its base (the unpatched decompile
    file a reference patch starts from, else the input itself), when the function has x87 compares"""
    base = {t: b for t, b in (l.rstrip('\n').split('\t') for l in open('tools/refpatches/MANIFEST.tsv')
                              if l.strip() and not l.startswith('#'))}.get(s)
    basef = DEC + '/' + base if base else src_path(s)
    rel = os.path.relpath(basef, DEC).replace(os.sep, '/')
    nanf = '%s/%sn/%s' % (DEC, rel.split('/')[0], os.path.basename(basef))
    return ['--nan', nanf, '--nanbase', basef] if os.path.isfile(nanf) else []


def apply_patches():
    """Every hand-made c2rs input from its reference patch (tools/refpatches/MANIFEST.tsv: target, base)."""
    n = 0
    for line in open('tools/refpatches/MANIFEST.tsv'):
        if line.startswith('#') or not line.strip():
            continue
        target, base = line.rstrip('\n').split('\t')
        out = src_path(target)
        pats = ['tools/refpatches/%s.rp' % target] + sorted(glob.glob('tools/refpatches/%s.*.rp' % target))
        os.makedirs(os.path.dirname(out), exist_ok=True)
        r = subprocess.run([PY, 'tools/refpatch.py', 'apply', DEC + '/' + base] + pats + [out])
        if r.returncode == 4:
            # the decompile is not the release's here (Ghidra varies between runs / machines): exit 5, the build
            # decompiles again; any other failure is a real error (no retry)
            print('the decompile differs from the reference: no reference patch for %s' % base, flush=True)
            sys.exit(5)
        if r.returncode:
            sys.exit('reference patch failed for %s (exit %d)' % (base, r.returncode))
        n += 1
    print('refpatch: %d inputs' % n)


def write(path, data):
    open(path, 'wb').write(data)
    print('%s: %d functions' % (path, len(re.findall(rb'^pub fn ', data, re.M))))


def gen_sim(exe):
    std = ['--calls', 'tools/c2rs_calls/common.py', '--asm-types', exe, '--ghidra-types', DEC + '/globaltypes.tsv',
           '--gen', SIM_GEN] + os.environ.get('TRACEALL', '').split()
    out = (b'//! Generated code (port4/tools/c2rs.py + c2rs_gen.sh). Do not edit: fix the tool or the listed inputs.\n'
           b'//! Raw mem.*(addr) accesses are allowed here (coordinator decision 2026-11-17; named accessors = planned cleanup).\n'
           b'#![allow(clippy::all)]\n'
           b'use crate::mem::Mem; use crate::Sim; use crate::phase_b::OutsideB; #[allow(unused_imports)] use crate::anim::SCRATCH;\n')
    out += c2rs(['--prelude'])
    res = iter(c2rs_many([([src_path(s)] + nan_args(s) + opts(o) + std,) for s, o in x87_rows(SIM_FNS) if s != 'ECHO']))
    for s, o in SIM_FNS:
        if s == 'ECHO':
            out += b''.join(x.encode() + b'\n' for x in o)
            continue
        out += next(res) + b'\n'
    write('sim/src/gen/mod.rs', out)
    subprocess.run([PY, 'tools/c2rs_split.py', 'sim/src/gen/mod.rs'], check=True)
    rows = []   # stale-store sites c2rs found (function, C line, first byte, end byte) for mem::stale_bytes
    for p in sorted(glob.glob('sim/src/gen/fns/f_*.rs')):
        f = os.path.basename(p)[2:10]
        for ln, lo, hi in re.findall(r'// c2rs stale store: line (\d+) bytes (\d+)\.\.(\d+)', open(p).read()):
            rows.append('    (0x%s, %s, %s, %s),' % (f, ln, lo, hi))
    open('sim/src/gen/stale.rs', 'w', newline='\n', encoding='utf-8').write(
        '//! Generated by c2rs_gen.sh: stack-garbage stores found by c2rs (function, C line, first byte, end byte).\n'
        'pub const STALE_STORES: &[(u32, u32, u32, u32)] = &[\n' + '\n'.join(rows) + '\n];\n')
    m = open('sim/src/gen/mod.rs').read()
    if not re.search(r'^pub mod stale;$', m, re.M):
        open('sim/src/gen/mod.rs', 'a', newline='\n', encoding='utf-8').write('pub mod stale;\n')
    # 0.4.0 performance rewrites (release/0.4.0-PERF-MECHANISM.md): the hand-written replacements' selection list; its
    # explicit `pub use` lines shadow the glob re-exports above, so every caller of a replaced function reaches it
    m = open('sim/src/gen/mod.rs').read()
    if 'include!("../perf/select.rs");' not in m:
        open('sim/src/gen/mod.rs', 'a', newline='\n', encoding='utf-8').write('include!("../perf/select.rs");\n')
    open('sim/src/gen/script.rs', 'wb').write(
        subprocess.run([PY, 'tools/c2rs_script.py', exe, SIM_GEN], stdout=subprocess.PIPE, check=True).stdout)


def gen_render(exe):
    env = dict(os.environ, C2RS_DEC3=DEC + '/dec3', C2RS_DEC3_FNS=RENDER_DEC3)
    std = ['--calls', 'tools/c2rs_calls/common.py', '--calls', 'tools/c2rs_calls/render.py', '--asm-types', exe,
           '--ghidra-types', DEC + '/globaltypes.tsv', '--glslots', 'tools/c2rs_in/glslots.tsv',
           '--glprotos', DEC + '/scripts/gl_protos.txt', '--gen', RENDER_GEN]
    out = b'// Generated by tools/render_gen.sh (c2rs) from the Ghidra decompile. Do not edit: fix the tool.\n'
    out += b''.join(r + b'\n' for r in c2rs_many([([src_path(s)] + nan_args(s) + std + opts(o), env) for s, o in x87_rows(RENDER_FNS)]))
    write('render/src/gen_render.rs', out)


def gen_loader(exe):
    lf = ' '.join(os.path.basename(s) for s, o in LOADER_FNS)
    env = dict(os.environ, C2RS_DEC3=DEC + '/dec5', C2RS_DEC3_FNS=lf)
    std = ['--calls', 'tools/c2rs_calls/common.py', '--calls', 'tools/c2rs_calls/render.py', '--calls',
           'tools/c2rs_calls/loader.py', '--asm-types', exe, '--ghidra-types', DEC + '/globaltypes.tsv', '--gen', LOADER_GEN]
    out = b'// Generated by tools/loader_gen.sh (c2rs) from the Ghidra re-decompile decomp/dec5. Do not edit: fix the tool.\n'
    out += b''.join(r + b'\n' for r in c2rs_many([([src_path(s)] + nan_args(s) + opts(o) + std, env) for s, o in x87_rows(LOADER_FNS)]))
    write('render/src/gen_loader.rs', out)


def pick_objdump():
    """The disassembler c2rs reads: $C2RS_OBJDUMP, else GNU objdump, else llvm-objdump (PATH or the Rust toolchain's
    llvm-tools component); c2rs normalises llvm-objdump to GNU's format (same generated sources, checked 2026-11-27)."""
    import shutil
    if os.environ.get('C2RS_OBJDUMP'):
        return os.environ['C2RS_OBJDUMP']
    gnu = shutil.which('objdump')
    if gnu and 'GNU' in subprocess.run([gnu, '--version'], capture_output=True, text=True).stdout:
        return gnu
    llvm = shutil.which('llvm-objdump')
    if not llvm:
        try:
            root = subprocess.run(['rustc', '--print', 'sysroot'], capture_output=True, text=True, check=True).stdout.strip()
            host = re.search(r'host: (\S+)', subprocess.run(['rustc', '-vV'], capture_output=True, text=True).stdout)[1]
            cand = os.path.join(root, 'lib', 'rustlib', host, 'bin', 'llvm-objdump' + ('.exe' if os.name == 'nt' else ''))
            llvm = cand if os.path.exists(cand) else None
        except (OSError, subprocess.CalledProcessError, TypeError):
            llvm = None
    if not llvm:
        sys.exit('no disassembler: install GNU binutils or `rustup component add llvm-tools`')
    return llvm


def main():
    global JOBS
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--exe', default='../run/game/bin/bugs.exe')
    ap.add_argument('--only', action='append', choices=['sim', 'render', 'loader'])
    ap.add_argument('--no-patch', action='store_true')
    ap.add_argument('--jobs', type=int, default=JOBS, help='parallel c2rs runs (default: all cores)')
    ap.add_argument('--x87', type=int, choices=[0, 1], default=1, help='the x87 generation (finding 19); 0: as before it')
    ap.add_argument('--x87-helpers', default=os.environ.get('RENOWHERE_X87_HELPERS'),
                    help='the x87 helper table to use (default: tools/editions/x87helpers.<edition>.tsv)')
    a = ap.parse_args()
    os.chdir(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    exe = os.path.abspath(a.exe) if os.path.isabs(a.exe) else a.exe
    JOBS = max(1, a.jobs)
    global X87
    X87 = a.x87 == 1
    os.environ['PYTHONUTF8'] = '1'   # child Pythons read / write UTF-8 on every OS
    sys.path.insert(0, 'tools'); import edition
    if not os.path.isfile(exe):
        sys.exit('bugs.exe not found: %s' % exe)
    ed = edition.identify(exe)
    if ed is None:
        sys.exit('unsupported bugs.exe: %s' % exe)
    xtable = x87_table(ed, edition.EDITIONS[ed][0], a.x87_helpers) if X87 else None
    exe_own = exe   # the edition's own exe (the x87 helpers are translated at its own addresses)
    if edition.EDITIONS[ed][1]:   # another edition than US v1.6: c2rs reads its exe through the code-address map,
        os.environ['C2RS_ADDRMAP'] = ed   # and a copy whose code pointers in .text are the US ones (same listing)
        view = os.path.join(DEC, 'bugs.usview.exe')
        print('US view of the exe: %d code pointers' % edition.write_us_view(exe, view, edition.AddrMap(ed)))
        exe = view
    print('edition: %s' % edition.EDITIONS[ed][2])
    os.environ['C2RS_OBJDUMP'] = pick_objdump()
    print('disassembler: %s' % os.environ['C2RS_OBJDUMP'])
    if not a.no_patch:
        apply_patches()
    for part in a.only or ['sim', 'render', 'loader']:
        {'sim': gen_sim, 'render': gen_render, 'loader': gen_loader}[part](exe)
    if not a.only or 'render' in a.only:
        gen_x87(exe_own, xtable)
    if not a.only or 'render' in a.only or 'loader' in a.only:
        # the render host's call-by-address index over all generated functions
        subprocess.run([PY, 'tools/fnindex.py', 'render/src/byaddr.rs', '--srcs',
                        'render/src/gen_render.rs:crate::gen::,render/src/gen_loader.rs:crate::gen::', '--with-sim'],
                       check=True, stdout=subprocess.DEVNULL)
    if no_bypass() != 0:
        sys.exit(4)
    if not a.only:
        sys.exit(check_manifest(manifest_of(ed)))


# 0.4.0 performance rewrites (release/0.4.0-PERF-MECHANISM.md, advisor condition a): a replacement is selected by
# shadowing the glob re-export of its generated original, so a call that names the original's own module path
# (fns::f_X / generated::f_X) would silently bypass it. Generated code and the call-by-address indexes must not.
BYPASS_FILES = ['sim/src/gen/fns/*.rs', 'sim/src/gen/script.rs', 'sim/src/gen/mod.rs', 'render/src/gen_render.rs',
                'render/src/gen_loader.rs', 'render/src/byaddr.rs', 'sim/examples/common/byaddr.rs', 'render/examples/rbyaddr.rs']
BYPASS = re.compile(r'\b(?:fns|generated)::f_[0-9a-f]{8}\b')


def no_bypass():
    """0 when no generated file calls a generated function by its own module path (the glob re-export lines
    `pub use fns::f_X::*;` of sim/src/gen/mod.rs are the selection mechanism itself and allowed)"""
    bad = []
    for pat in BYPASS_FILES:
        for p in sorted(glob.glob(pat)):
            for n, line in enumerate(open(p, encoding='utf-8', errors='replace'), 1):
                if line.startswith('pub use fns::') or line.startswith('pub mod '):
                    continue
                if BYPASS.search(line):
                    bad.append('%s:%d' % (p, n))
    if bad:
        print('generated code calls a generated function past the replacement selection (%d sites, first %s)' % (len(bad), bad[0]))
        return 4
    return 0


# every file gen writes that the build reads: whole folders (any file, not only the expected names), so a missing or an
# extra file changes the list and fails the check like a changed one (hotfix 0.2.4); sim/src/gen/selftest.rs is
# hand-written (the translator's tests), not generated
GENERATED = ['sim/src/gen/*', 'sim/src/gen/fns/*', 'render/src/gen_render.rs', 'render/src/gen_loader.rs',
             'render/src/byaddr.rs', 'render/src/byaddr.tsv', 'tools/c2rs_in/*.c', 'render/src/x87gen.rs']
NOT_GENERATED = {'sim/src/gen/selftest.rs', 'sim/src/gen/fns'}


def manifest_of(ed):
    """the reference list of generated sources of an edition: US v1.6 tools/ghidra/gen.sha256, others
    tools/editions/gen.<name>.sha256"""
    return 'tools/ghidra/gen.sha256' if ed == 'us16' else 'tools/editions/gen.%s.sha256' % ed


def check_manifest(ref='tools/ghidra/gen.sha256'):
    """SHA-256 of every generated source vs the edition's reference list (the build ID = hash of that list). 0 = match."""
    import hashlib
    rows = []
    for pat in GENERATED:
        for p in sorted(glob.glob(pat)):
            if p.replace(os.sep, '/') in NOT_GENERATED:
                continue
            rows.append('%s  %s' % (hashlib.sha256(open(p, 'rb').read()).hexdigest(), p.replace(os.sep, '/')))
    got = '\n'.join(rows) + '\n'
    open('gen.sha256', 'w', encoding='utf-8', newline='\n').write(got)
    want = open(ref).read() if os.path.exists(ref) else ''
    bid = hashlib.sha256(got.encode()).hexdigest()[:16]
    if got == want:
        print('generated sources match the reference: build %s' % bid)
        return 0
    bad = sorted(set(got.splitlines()) ^ set(want.splitlines()))
    print('generated sources differ from the reference (%d lines, first: %s); see gen.sha256' % (len(bad), bad[:1]))
    return 3


if __name__ == '__main__':
    main()
