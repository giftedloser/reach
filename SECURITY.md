# Security

**Please don't open a public issue for a vulnerability.** Report it privately
through GitHub: **Security → Report a vulnerability** on this repository. You'll
get a reply within a few days, and credit if you'd like it.

Where things live, for context:

- Reach keeps its settings and connections in `%APPDATA%\Reach`.
- Credential passwords are in Windows Credential Manager. When a connection that
  uses one opens, Reach gives Remote Desktop that sign-in for that host as a
  credential Windows drops at sign-out, or updates the one already saved there.
- Remote Desktop makes the connection and checks the server; Reach itself uses no
  network.

Only the latest version gets fixes.
