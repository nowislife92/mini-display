# Shared fixtures

Byte-exact payloads that both sides test against.

- `wc-worst.json`: the worst-case waiting-chats write (docs/protocol.md
  "Board v2"). The firmware's `test_board_v2` parses it; the app's encoder
  must produce it byte for byte from the same four chats. It is built by the
  budget rule: serialize compactly with ASCII escapes; while the write is
  over 480 bytes, cut one character off the end of the title whose
  serialized form is longest (the first such entry on a tie); when titles
  can't shrink further, do the same to workspaces, then projects. The
  inputs: four chats, titles `"\` repeated 14 times except the third
  (`Long title with "quotes" ok`), `r` 65535, `n` 255, `d` 1.
