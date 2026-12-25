# Changelog

All notable changes to Vriksh, newest first. The app was called **CombiAgent** up to version 0.8.0.

The first 16 numbers were given afterwards, from the Git history. Each one stands for changes that were finished
together. Dates are in Indian time.

## Unreleased

Nothing yet.

## 0.17.1 - 2026-12-25

### Changed
- Vriksh runs on other PCs without the Visual C++ package from Microsoft.
- The agents have letters instead of the logos of their makers. A build of your own can use the logos.
- When dictation, the search or a graphics driver is missing, Vriksh says what is needed and where it comes from.

### Fixed
- One line too many in the **•••** menu.

## 0.17.0 - 2026-12-25

### Added
- **Downloads** in the browser, for the agent and for you. Vriksh asks where a file goes, shows how far it is, and then where it is.
- **Tabs** in the large view of the browser. You can look at any tab while the agent works in another.
- A PDF that is open in the browser can be saved.

### Changed
- Every agent can use the browser by itself. The switch "Browser in this chat" is gone, and sites on the internet open without a question.
  What cannot be taken back is still asked about, such as buying, sending or deleting.
- The large picture of the browser is sharp: one pixel of the page on one pixel of your screen.
- Sign-ins in the browser stay until the site ends them, also when Vriksh is closed.
- The browser costs an agent about 300 tokens in a message instead of 1,000.

### Security
- Private notes such as `project.md` stay out of Git by themselves. If Git keeps them already, Vriksh tells you.

## 0.16.0 - 2026-12-25

### Added
- **Key facts** in `project.md`: the goal, links, results and choices, which other saves cannot overwrite.
- Each chat has its own line under "Current state".
- An agent that takes over a chat can look up its older messages.
- New versions go in by themselves the next time Vriksh starts. If a new one does not start, the one before comes back.

### Changed
- Handing a chat to another agent is shorter: your messages, the final answers, the changed files and what failed, in at most about 1,500 tokens.
- A new chat in a Codex account is named after what you wrote, not after the text that Vriksh adds.
- Notes are fewer and shorter, and a changed recipe replaces the old one.
- When you state a lasting wish, the agent is reminded to save it.

### Security
- What looks like a password or key is hidden in the steps of an agent. It cannot find all of them.

### Fixed
- Normal sentences with words such as "token is" are no longer taken for a password.

## 0.15.0 - 2026-12-25

### Added
- "Saved to project.md" and "Saved to memory" open to show the exact lines and the reason, both with Undo.
- Vriksh asks before it adds to a `project.md` that it did not make.
- "Remember this about me" works for plain facts too, and always asks first.

### Changed
- The commands of an agent are in one closed section, "Running commands".
- A plain question saves nothing. Notes are kept only when files changed, or something was decided, learned or asked for.
- Claude Code's own memory is off inside Vriksh, so there is one place for what is remembered.

## 0.14.0 - 2026-12-25

### Changed
- The usage circle has 20 dots of 5% each, which fill bit by bit. The color moves from blue over yellow at 70% to red at 90%.
- The name beside the logo is wide and bold.

## 0.13.0 - 2026-12-25

### Added
- A usage circle beside the model, with a box for each limit and the tokens of the chat.
- Point at a chat on the left for its full name and the day it was last used.
- Scrolling with the middle mouse button.
- **Esc** cancels a voice recording.

### Changed
- New icon: a white tree on a black rounded square. The name beside the logo is in capitals.
- Models and efforts are listed by their real names only, without "Usual".
- The microphone and plus buttons are animated.
- No dates under Recents.
- `Vriksh.exe` is in the main folder of the project. The biggest source files are split by subject.

## 0.12.0 - 2026-12-25

### Added
- **Settings > Tools**: add an MCP server or a skill once and use it with every agent, for one chat or a whole project.
- Vriksh shows the whole command before a server's first run, and asks before each use of a tool.
- Keys for these servers are kept by Windows Credential Manager.
- Steps to set up Blender.
- A list of the plugins that each agent has.

## 0.11.0 - 2026-12-25

### Added
- **Grok Build**, formerly Cursor, as an agent.
- One browser for all agents, with a live picture and **Take over** for signing in.
- A memory for all projects in the `.vriksh` folder: a page about you, a list of your projects, and what worked.

### Fixed
- A chat whose messages cannot be read is never deleted when it is closed.
- A file that is in the way of a folder is named in plain words.

## 0.10.0 - 2026-12-25

### Added
- **Projects** in the sidebar, with a name, several folders, a primary folder, pins and their own chats.
- Copy, like and dislike below each reply. Copy or edit your own messages.
- One button that sends and stops.

### Changed
- An agent gets a short start instead of reading all of `project.md`, which saves tokens.

### Fixed
- Replies start on the same line.

## 0.9.0 - 2026-12-25

### Changed
- **CombiAgent is now Vriksh**: Versatile Runtime Integrating Knowledge, Skills & History. Chats and accounts move over by themselves.
- New tree logo and icon.

### Fixed
- A Codex chat that could not be continued starts again by itself.
- Notes that Windows blocked are saved when you come back to the window.

## 0.8.0 - 2026-12-24

### Added
- **Add agent**: find or install an agent, sign in and name it. Any number of accounts.
- Agents can be renamed, moved and removed. Two entries with the same account are marked.
- A first start with no agents connected.
- A build switch that shows letters instead of the agents' logos, for a public version.

### Fixed
- A chat without a project folder writes nothing where the app was started.

## 0.7.0 - 2026-12-24

### Added
- An **Accounts** menu.
- Warnings can be closed.

### Changed
- Every button and row is lined up, and the pill shapes are gone.

### Fixed
- The status of a chat is no longer cut off.
- The question before a sign-out says what else it affects.

## 0.6.0 - 2026-12-24

### Added
- Voice dictation that runs on your PC.
- Change the agent in the middle of a chat.
- Search in past chats.

### Changed
- New window: past chats on the left, active chats on the right, and a simpler message box.

### Fixed
- "Try again", slash commands and the setting for calls between agents work after a change of agent.
- The microphone stops by itself when the window is not drawn.

## 0.5.0 - 2026-12-24

### Changed
- Dark glass look over the blurred desktop picture, with a strength setting.

### Fixed
- Missing, plain and changing desktop pictures.
- Agents no longer follow a Windows setting that sends them to another server. That made Claude chats hang.
- A silent agent says what it waits for.

## 0.4.0 - 2026-12-24

### Added
- A newer Claude Code kept for this app only, with Opus 5.6 and Sonnet 5.6.
- Claude Code's own skills are listed.

## 0.3.0 - 2026-12-24

### Added
- Search in a project's documents and code, off until you turn it on.

### Changed
- Models are shown with their real numbers.
- Signing in is easier.

### Fixed
- Notes are kept when Windows blocks a folder, with a clear message.

## 0.2.0 - 2026-12-24

### Added
- **Recipes**: how a result you liked was made is saved, with Undo.
- Agents can ask each other for help. You are asked first.

## 0.1.0 - 2026-12-24

The first version.

### Added
- Claude Code, Codex with three separate accounts, and OpenCode in one window, each chat with its own agent, model and effort.
- Several chats can work at the same time.
- Questions for approval, pasted pictures and saved chats.
- `project.md`, the memory that all agents of a project share.
- Codex runs in a sandbox that needs no administrator prompt.
