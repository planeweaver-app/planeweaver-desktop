# Security policy

## Reporting a vulnerability

Please report suspected vulnerabilities through GitHub's private vulnerability
reporting: open the **Security** tab of this repository and choose **Report a
vulnerability**. The report is visible only to the maintainer and to you.

Do not open a public issue for a security problem, and do not include the
details in a pull request.

Please include:

- what the problem is and where it shows (the window, the projector, the cast
  sender, the file dialogs);
- the version or commit you tested and your operating system;
- the smallest reproducer you have (a campaign folder, a map, a video file);
- what an attacker gains or what data is exposed.

## What is in scope

This repository is the desktop client: the window and its chrome, the fog
brush, the tokens, the campaign library, the notes and media sheets, the
players' window, screen capture and the Chromecast sender. Useful reports
include a way for a player to see what the game master has not published, a
video or image file that crashes or escapes the presentation, a cast sender
that sends to a receiver it was not asked to, and a desktop entry or install
step that writes outside the paths it documents.

The domain rules and the extension ABI live in
[`planeweaver-core`](https://github.com/planeweaver-app/planeweaver-core),
which has its own security policy.

## What to expect

This is a pre-release project with one maintainer. Reports are read as soon
as they can be, and a fix is prepared before any public note is written. No
bug bounty is offered. The latest pre-release is the supported version;
older builds are not patched.
