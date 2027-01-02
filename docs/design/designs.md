# Three designs to click through, and how to test them

Second part of story 201, 2027-01-01. It follows [`ui-analysis.md`](ui-analysis.md). **Nothing of this is built into Beam, and no design is chosen yet.**

**The click dummy:** [`prototype/index.html`](prototype/index.html), one file without dependencies; open it in a browser. The dark bar on top belongs to the
dummy: design A, B or C; modeller or reader; window, tablet or phone; German or English. A link can carry the choice: `index.html#b-read-tablet`.

What works: search and commands (Ctrl+K), views, drawing, connecting, naming, moving, undo, properties, comments, the checks, a start page (☰ › Close model). What
Beam has today and no design changes (export, settings, …) only says so. Relationships are offered by a simplified rule. Nothing is saved.

## What is the same in all three

These follow from the analysis and are not up for choice, unless the tests speak against them.

- One short row at the top: menu, name of the model, undo, **one field for searching and commands**, comments, share.
- A menu ☰ holds every command once. Context menus have 7 entries instead of 35.
- A new view has a button; a new model starts with an empty view and says what to do next.
- A double click on the empty view asks for the element; a selected figure shows the few things that are done with it most.
- **Readers** see no editing tools. They read, search, and **comment**. Relationships are in plain words for them ("supports" for Serving).
- **Narrow windows:** tree and details slide in over the view. On a phone: views as pictures, search, info, comments; no drawing.

## Where they differ

| | A · Archi, tidied | B · Properties on the right | C · Workspaces |
|---|---|---|---|
| | ![A](images/draft-a.png) | ![B](images/draft-b.png) | ![C](images/draft-c.png) |
| **Properties** | Below, as in Archi | Right, always there | Right, only with something selected |
| **Palette** | Right, 136 pixels, with names, all types | Left of the view, 48 pixels, the six used most, the rest behind "…" | Floats at the bottom of the view, same types as B |
| **Checks, compare, releases** | In the lower panel, chosen from a menu | Checks below the view; the others as tabs beside the views | Workspace "Versions"; checks in "Analyse" |
| **Query, scripts, analysis** | In the lower panel | As tabs beside the views; analysis below the view | Workspace "Analyse" |
| **Readers begin with** | The first view | The first view | All views as pictures |
| **The view's share**, 1,440 × 900, German, one element selected (today 34 %) | 50 % (49.6) | 53 % | 51 % |
| The same at 1,200 × 800 (today 24 %) | 43 % | 45 % | 42 % |
| **For it** | Least to relearn | Long forms fit; room for big tools | Clear order; room for what is coming |
| **Against it** | Tools share 214 pixels of height | Names of types only as tooltips | The view gets narrower when something is selected; furthest from Archi |

The share of 50 % that the analysis asks for is met by B and C and missed by a hair by A. On screens this small the difference is less than it looked on paper:
**the shared changes bring most of the gain**, so the choice should rest on how people work with each design.

![Reader on a phone](images/draft-reader-phone.png)

## The test

**Question:** with which design do people from Archi get along best, and do readers manage without help?

| | |
|---|---|
| **Who** | 5 people would be good, 3 are enough to start: two or more from Archi, one new to modelling, one reader |
| **How long** | 30 to 40 minutes each |
| **Where** | At their own computer, screen shared. Readers on a tablet or phone |
| **Order** | Each person sees two designs. Change which one comes first: A then B, B then C, C then A. What comes second is always easier |

**How it goes**

1. Say: "We test the drafts, not you. Please say aloud what you are looking for." Ask for permission before recording anything.
2. Choose the design and the role in the bar, then **Start test**. Modellers get 7 tasks, readers 5. The dummy shows each task and counts time and clicks.
3. Do not help. If they are stuck for two minutes: "I give up" is a result too.
4. After each task: how easy was it (1 to 5), and where did they look first?
5. At the end: what did they like, what was in the way? **Copy result** puts everything on the clipboard; nothing is sent anywhere. Paste it into the notes.
   Write down "person 1, comes from Archi", not names.
6. After the second design: "Which one would you want to work with every day, and why?"

**How to read the results**

- A design is out if two people give up on the same frequent task (find, create, connect, properties).
- Where somebody looks first counts more than the time; so few people give no reliable averages.
- The same trouble in all designs is trouble with a shared part: change that part, not the design.
- If the designs are close, the one nearer to Archi wins, because those people come first.

**What the dummy cannot tell:** how large models feel, nesting, routing lines, several people at once, and how good the real relationship rules are.

## After the choice

The choice and its reasons go into `docs/DECISIONS.md`; stories 202 to 205, 212, 223, 85 and 163 are written anew from it. The dummy is thrown away; none of its code goes into Beam.
