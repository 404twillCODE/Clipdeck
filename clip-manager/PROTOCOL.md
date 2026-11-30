# How computers talk, and the rules that keep every version working

Any version from 1.0 on must work with any other, in both directions. A computer may never
be updated. These rules are permanent.

## Fixed forever

- TCP and UDP port `39741`, Private networks only.
- Discovery: `Clipdeck discovery 1 <name>` answered by `Clipdeck/1 <name>`.
- Noise `XX_25519_ChaChaPoly_BLAKE2s`, then each side sends `approved`.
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
