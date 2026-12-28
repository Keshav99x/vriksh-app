# Privacy

Vriksh runs on your PC. It has no server of its own, no account, no advertising and no usage statistics. The people who make Vriksh get nothing from it.

## What stays on your PC

- Your chats, settings and the agents' own folders, in `%LOCALAPPDATA%\Vriksh`.
- Copies of your project, one for each agent, only while several agents do one job. They go when you end the job. Files that are known to hold keys, and files that Git ignores, are not copied.
- Packed copies of the files in your projects, so that you can undo what an agent changed, also in `%LOCALAPPDATA%\Vriksh`. They go after 30 days. Files
  that are known to hold keys, such as `.env`, are not copied. **Settings > Files** deletes the copies or switches this off.
- What agents remember about you and your projects, in `.vriksh` in your user folder and in the notes of each project.
- Keys of tools that you add, and your sign-ins at them, in the Credential Manager of Windows.
- Your voice. Dictation turns it into text on your PC.
- The search in your documents and the map of your code.

## What leaves your PC, and when

| What | To whom | When |
|---|---|---|
| Your messages, the notes of the project, and the files and results that the agent works with | The maker of the agent you picked, or the model you chose in it | When you send a message. Their own privacy terms count: [Anthropic](https://www.anthropic.com/legal/privacy), [OpenAI](https://openai.com/policies/privacy-policy/), [xAI](https://x.ai/legal/privacy-policy), [OpenCode](https://opencode.ai/legal/privacy-policy) |
| The question which version of Vriksh is the newest | GitHub | When Vriksh starts and once a day. Switch it off in **Settings > About** |
| Downloads of a new version, an agent, the extra tools, dictation or skills | GitHub, Anthropic, npm, Node.js, Python's store (PyPI) or Hugging Face | Only after you click |
| The question which version of an agent is the newest | The maker of the agent, or the store where it publishes | Only after you click **Look for a newer one** |
| The words you search for in the list of servers | The official list of MCP servers, registry.modelcontextprotocol.io | Only after you click **Search** |
| The saves of your project, and its branches | The place where you keep it, such as GitHub | Only after you click **Send** or **Get** in Git |
| Your messages to a free model | The service that you picked. **Settings > Free models** says which ones learn from it | When you send a message |
| The name of a model for your own PC | Ollama, which loads it from ollama.com | Only after you click |
| Your sign-in at an added server | That server, and the place where it lets you sign in | When you sign in, and when an agent uses it |
| The address of a picture that is named in a reply | The website where the picture is | Only after you click **Load picture** |
| What a website or an added tool gets | That website or tool | When an agent uses the browser, or a tool that you switched on |
| Whether you are signed in and how much of your limits is used | The maker of the agent | When its program runs |

Such a request holds no name and nothing from your chats, unless the table says so. Like every website, the other side sees your internet address.

When you change the agent in a chat, the new agent gets what it needs to carry on. So the maker of the new agent also gets a part of what you said before.

What looks like a password or key in the steps of an agent is hidden in the window. Not everything can be found, so do not type passwords into a chat.

## Delete everything

Remove Vriksh on the Apps page of Windows, or delete `Vriksh.exe` with its folder. Then delete `%LOCALAPPDATA%\Vriksh`, and `.vriksh` in your user folder. In your projects, delete `project.md`, `context.md`
and `.vriksh` if you do not want to keep the notes. What the maker of an agent has kept is deleted with them.

## Questions

Open an [issue](https://github.com/Keshav99x/vriksh-app/issues). Everyone can read it, so leave private things out.
