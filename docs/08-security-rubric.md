# 08 Security Rubric

**Covers:** how safe an installation is, in points, and what is missing. **Does not cover:** threats
and how to report a hole: see [SECURITY.md](../SECURITY.md).

## 8.1 Use it

```bash
make security                                # on the running stack, takes a few seconds
ADMIN=name:password make security            # when admin has a password of its own
MIN=75 make security                         # fails below 75 points
```

It asks the running system, not the documents. It makes one login for itself and removes it again.
One name that does not exist gets six wrong passwords; no real login is locked.

## 8.2 How it counts

- Each criterion has 1 to 3 points: 3 when a stranger could see or change something without it.
- `MET` gives the points, `NOT MET` gives none. `OPEN` is a known gap that nobody has closed: it costs
  its points in every installation, so the result cannot look better than it is.
- Some criteria are a **must**. One that fails is a hole: the result is `NOT SAFE`, the command fails,
  and the points do not matter.
- Each part gets a level from 0 to 4:

| Level | Points of the part | Meaning |
|---|---|---|
| 0 | below 25 % | Nothing to rely on |
| 1 | from 25 % | Single measures |
| 2 | from 50 % | The basics, with gaps |
| 3 | from 75 % | Good, gaps are known |
| 4 | all | Everything on this list |

The whole: from 90 strong, from 75 good, from 50 basic, below that weak.

## 8.3 The ten parts

| Part | Asks | Points |
|---|---|---|
| 1 Door and login | Nothing without a login, wrong passwords, cookie, TLS, second factor | 12 |
| 2 The page in the browser | Only our own scripts, no frames, nothing kept | 8 |
| 3 Who may do what | Roles, forged headers, other websites, passwords of cameras | 12 |
| 4 Messages on phones | Which addresses are allowed, who has the list, what is shown | 8 |
| 5 Meaning, rules and answers | Ontology, shapes, OPA and signatures cannot be got round | 12 |
| 6 Containers | Rights, own files, limits, root | 10 |
| 7 Networks | No way out for the inner ones, open ports, TLS inside | 10 |
| 8 Secrets | Not in Git, not in settings of containers, length, change | 9 |
| 9 What it is made of | Exact versions, known holes, signed images | 7 |
| 10 Privacy, records, proof | Raw data, encryption, who looked, test from outside | 10 |

## 8.4 What is missing now

A new installation of this version reaches **82 of 98 points: 83 of 100, good**. Every must is met.
These cost the rest, the most useful first:

| Gap | Points | What would close it |
|---|---|---|
| No test from outside | 3 | A penetration test by somebody who did not build it |
| A second factor for administrators | 2 | Codes from an app at the login |
| Who looked at a clear picture or video is not recorded | 2 | A record in the store, with a page |
| Database, pictures and backups are not encrypted | 2 | Encrypt the disk of the computer now. Later: encrypted backups |
| Services inside talk without TLS and passwords | 2 | A certificate for each service |
| Everybody sees all cameras | 1 | Cameras for each login |
| `caddy` works as root in its container, without rights | 1 | A user of its own |
| Secrets do not change by themselves | 1 | A command that replaces them one after the other |
| Steps on GitHub are not fixed to an exact version | 1 | The commit in place of `@v4` |
| No signed list of what is in an image | 1 | SBOM and signature when images are published |

**What it cannot say:** a high number is not a proof. It looks for the holes that are on the list and
no others.
