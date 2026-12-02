# 0038: Lines across containers and from a container into what it holds

Status: accepted, 2026-12-02 (REQ-055). Extends [0013](0013-containers-like-graphviz.md)
and [0027](0027-a-line-within-a-rank.md) in the shared layout of state,
structure and Mermaid graph diagrams (`graph::open`, `graph::nest`,
`graph::across`).

## Context

Two kinds of container lines in PlantUML and Mermaid still declined or fell
back to Java PlantUML:

1. **A direction across the flow between boxes of different containers**
   (`[A] -right-> [B]` with `A` in `P` and `B` in `Q`, or `(Student, Course) ..
   Enrollment` where `Enrollment` stands outside the package of the pair).
   [0027](0027-a-line-within-a-rank.md) holds two boxes in one rank within
   their container (`hold::Unheld::Apart` stops at a frame's border), because
   in [0013](0013-containers-like-graphviz.md) each frame ranked its own boxes
   without coupling a rank across sibling frames.
2. **A line between a container and something inside it** (`Server --> [App]`
   with `App` inside `Server`, `foo1.foo2 +-- foo1.foo2.foo3`, or a rectangle
   referencing a use case inside itself). `meeting` required disjoint subtrees
   under a common parent, and `graph::across` routed between sibling subtrees,
   never from a container's own border in to one of its descendants.

## Decision

1. **Cross-frame level lines couple frame rank offsets and sibling frame order.**
   When a drawn line with `level = Some(after)` joins two boxes whose frames
   open into one layout, `graph::nest` groups frames connected by level lines
   into rigid offset components (`offset(Q) - offset(P) = local_rank(A) -
   local_rank(B)`) before shifting components downward for flow edges, and
   orders `Q` after `P` (or before, when `!after`) on the ranks they share.
   The line itself is routed across the gap between the two boxes at their
   shared rank, with its label centered in the gap between their frames so it
   never sits on a frame's border. Manual `hold` hints (`' hold …`) stay
   container-local, as [0021](0021-boxes-held-in-place.md) specifies.
2. **A line between a container and its own member routes inside the container's
   border.** Such a crossing is stored on the group that holds the outer
   container (`across::holding`), keeping the outer container's inner scene
   intact and adding inward room (`INWARD_ROOM`, `INWARD_ASIDE`) around its
   body when an inward line meets it. `graph::across` starts or ends the line
   on the container's inner border (below its title band when one is drawn, or
   down its side) and routes orthogonally to the descendant while treating
   sibling boxes as obstacles. Folding the outer container drops an inward
   line whose both ends collapse to the folded box (`Folds::settle`).

## Consequences

- State, class, component, deployment and Mermaid diagrams share both rules
  without per-drawer special cases.
- Diagrams without cross-container level lines or container-to-member lines
  keep their exact ranks, orders and routes.
- Lint (`W009` / `--strict`) no longer flags either construct as Java-only.
