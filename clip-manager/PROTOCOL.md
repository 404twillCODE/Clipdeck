# How computers talk, and the rules that keep every version working

Any version from 1.0 on must work with any other, in both directions. A computer may never
be updated. These rules are permanent.

## Fixed forever

- TCP and UDP port `39741`, Private networks only.
- Discovery: `Clipdeck discovery 1 <name>` answered by `Clipdeck/1 <name>`.
- Noise `XX_25519_ChaChaPoly_BLAKE2s`. Every packet is a big-endian `u16` length and body.
- Then, encrypted: the listener sends SHA-256 of 32 random bytes, the caller sends 32
  random bytes, the listener sends its own. The six digits are the first four bytes of
  SHA-256(handshake hash, caller's bytes, listener's bytes) as a number, modulo 1,000,000.
  Then each side sends `approved`.
- The first message, the welcome, `hello:`, `game:`, `save` and `ok` are single packets of at
  most 2,000 bytes. The welcome must stay one packet.
- Requests, replies and video pieces are split into packets that each begin with one byte:
  1 when more follows, 0 on the last. A request is at most 1 MiB.
- A browsing connection starts with `clipdeck/1 ` followed by JSON about the caller. The
  library computer answers `{"clipdeck":1,"version":"x.y.z","commands":[...]}`.
- Any other first message starts a game-report connection. Every message on it is answered
  with `ok`, whether it is understood or not.
- A request is `{"cmd":..., "args":{...}}`. A reply is `{"ok":...}`, `{"err":"text"}`, or
  `{"wait":true}` while work continues.
- A request the other side does not know is answered with `"code":"unsupported"`.

## When changing things

- Add commands, arguments and reply fields. Never remove or rename them, or change what one
  means. A different meaning needs a new name.
- Treat every new argument and field as possibly missing, and ignore unknown ones.
- Screens must cope with an older library computer: hide or explain what its `commands` list
  does not have.

Versions before 1.0, and the earlier SpliceWren apps, do not follow this and cannot connect.

## Added since 1.0.0

- 1.0.2: `trim_clip` (`id`, `start`, `end`, `length`) replaces a clip with the part kept. `length`
  is what the caller was looking at; a clip that no longer has it is refused.
  `export_clip` still makes a separate copy. `rename_game` (`from`, `to`), and the `game`
  action of `manage`.
- 1.5.0: `trim_clip` and `export_clip` take `pieces` (a list of `[start, end]` to keep) and `zoom`
  (`x`, `y`, `w`, `h` as fractions of the picture, or null). Without `pieces`, `start` and `end` are
  used. Callers send `start` and `end` too only for one piece with no zoom, which older versions
  can do; they refuse anything else.
- 2.3.0: the library computer's setup. `settings` replies `os`, `editable`, `source`, `library`,
  `options`, `notify` and `remote_delete`, and nothing else from its settings. `set_setting`
  (`key`, `value`; only `notify`), `suggest_folders` (`library`), `capture_folders`, `test_filename`
  (`options`, `name`), `preview` and `start` (`source`, `library`, `options`; `start` needs a
  matching `preview`), `stop`, `connect_obs` (`host`, `password`; the password is never sent back)
  and `retention` (`days`, `apply`). When the library computer has turned changes off, `settings` leaves out
  the folders and the rest are refused. A `preview` changes nothing there. Network folders not
  already set up there are refused. Applying `retention` also needs deletion allowed. Which computers may delete
  or change settings can never be set from another computer.
