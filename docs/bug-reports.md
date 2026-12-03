# Bug reports

Both apps have a bug button: the native beta in the top-right corner of the studio and of
the start page, the Studio (the Tauri app) beside Settings in its top bar. Pressing it opens **Report a bug**: a title, what happened,
how to make it happen again, and (on unless switched off) the app's details: version,
system, desktop, window size, workspace and tool. Nothing else is sent: no project, file
path, name or email.

## How a report travels

```
the app ── POST https://krayumi.com/api/bug-report ──▶ the website ── GitHub API ──▶ a new issue
                                                           └── BUGS_NOTIFY_URL (optional) ──▶ you
```

- The website files each report as an issue titled `Bug report: …`, labelled `bug` and
  `user-report`, with what was typed quoted and the app's details in a table. The app
  never holds a GitHub token.
- Issues are **public** (the repository is), and the window says so.
- Mentions (`@name`), issue links (`#12`), images and HTML in a report are made harmless,
  so a report can't ping anyone or load pictures from elsewhere.
- 5 reports per address, then one more every 10 minutes; reports are capped in length.
- The Studio sends it from its Rust side (`apps/studio/src-tauri/src/bug_report.rs`), so
  the window's content security policy stays closed to other sites; it keeps unsent
  reports in its data folder (`bug-reports/`), as the native app does.
- **Offline:** a report that can't reach the website (no connection, the site not up yet,
  too busy) is kept on the computer (the app's state folder, `bug-reports/`) and sent again
  about 45 seconds after the next start. A report the website refuses isn't kept; the
  window says why.

## Setting it up (on the server)

| Setting | What it is |
|---|---|
| `BUGS_GITHUB_TOKEN` | A **fine-grained** GitHub token: repository access *only* `InfernalSugar/krayumi`, permission **Issues: Read and write**, nothing else. Without it, reports are refused with 503 and the app keeps them to send later. |
| `BUGS_GITHUB_REPO` | Optional, `owner/name`. Default `InfernalSugar/krayumi`. |
| `BUGS_NOTIFY_URL` | Optional: where **you** are told about each report. Not decided yet (see below). |

## Being told about a report

- **Already today:** GitHub emails you about every new issue in a repository you watch
  (Watch → All activity, or Custom → Issues).
- **Later, `BUGS_NOTIFY_URL`:** the website POSTs a small JSON message for each report:

  ```json
  { "kind": "bug-report", "number": 512, "url": "https://github.com/…/issues/512",
    "title": "Undo skips a stroke", "version": "Krayumi 0.1.0-beta.3",
    "text": "New bug report #512: …", "content": "New bug report #512: …" }
  ```

  `text` and `content` hold the same one-line message, so it works as it is with a Slack
  webhook (`text`), a Discord webhook (`content`) or an ntfy topic (phone pushes). An email
  relay or the future Krayumi server (S16-T01) can read the same JSON. It carries only the
  title and the issue's link, never the rest of the report. A notification that fails never
  stops the issue being filed.

## Trying it locally

Run the website (`pnpm --filter @krayumi/web dev`) with `BUGS_GITHUB_TOKEN` set to a token
for a **test** repository and `BUGS_GITHUB_REPO` naming it, then start the app with
`KRAYUMI_BUG_URL=http://localhost:5173/api/bug-report`.
