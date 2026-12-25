# Connection test

`vriksh-probe` sends four very short live prompts to one agent and checks a streamed reply, a
picture by path, an approval, Stop, closing and resuming. Run on 24 December 2026, Windows 11:

| Check | Claude Code 2.1.358 | Codex 0.180.0 | OpenCode 1.18.13 |
| --- | --- | --- | --- |
| Streamed reply | yes | yes | yes |
| Picture by path | yes | yes | yes |
| Skills listed | yes | yes | yes |
| Approval asked and answered | yes | yes | yes |
| Stop ends the turn | yes | yes | yes |
| Stop ends the running command | yes | **no** | yes |
| Closing leaves no process | yes | yes | yes |
| Resume remembers | yes | yes | yes, but slow |

Notes:

- **Stop:** Codex ends its turn but leaves the command it started running. The app must therefore end
  the whole process tree on Stop and resume the conversation with the next message.
- **OpenCode resume:** in the last run the free default model gave the right answer but kept studying the
  picture again, so its turn did not end within the time limit. An earlier run ended in time.
- **Codex version:** 0.141.0 lists models that it then refuses, and refused both models tried
  (`gpt-5.4-mini`, `gpt-5.5`). 0.180.0 works.
- **Claude Code version:** 2.1.212 passed the same checks and lists older models only. 2.1.358 lists Opus 5.6,
  Sonnet 5.6, Fable 5.2 and Haiku 5.5. Opus 5.6 and Sonnet 5.6 each answered one prompt. A chat begun in one
  version carried on in the other, both ways.
- **Codex sandbox:** with `sandbox = "elevated"` in the user's Codex settings, a new Codex version
  waits for a Windows admin prompt before its first command. The test used
  `windows.sandbox="unelevated"` for its own run and did not change the settings file.
- **Models used:** Claude Haiku, `gpt-6-luna` at low effort, and OpenCode's default model without a
  sign-in. Effort was sent to Codex only; its effect was not measured.
