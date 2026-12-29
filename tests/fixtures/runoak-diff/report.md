<details>
<summary>Text definitions removed: 1</summary>

| Term | Removed Text Definition |
----|----|
| obsolete to be obsoleted (T:0000005) | Loses its definition. |

</details>

<details>
<summary>Nodes renamed: 4</summary>

| ID | Old Label | New Label |
----|----|----|
| T:0000004 | to be replaced | obsolete to be replaced |
| T:0000005 | to be obsoleted | obsolete to be obsoleted |
| T:0000002 | renamed term | renamed: "term" |
| T:0000007 | None | gets a name |

</details>

<details>
<summary>Nodes obsoleted without replacement: 2</summary>

| Term |
----|
| obsolete to be obsoleted (T:0000005) |
| obsolete from the start (T:0000011) |

</details>

<details>
<summary>Relationships removed: 7</summary>

| Subject| Predicate| Object|
----|----|----|
| obsolete to be replaced (T:0000004) | subClassOf (rdfs:subClassOf) |                root (T:0000001) |
| renamed: "term" (T:0000002) | has part (BFO:0000051) |                T:0000003 |
| T:0000003 | subClassOf (rdfs:subClassOf) |                root (T:0000001) |
| renamed: "term" (T:0000002) | subClassOf (rdfs:subClassOf) |                root (T:0000001) |
| renamed: "term" (T:0000002) | part of (BFO:0000050) |                root (T:0000001) |
| T:0000003 | T:old |                root (T:0000001) |
| obsolete to be obsoleted (T:0000005) | subClassOf (rdfs:subClassOf) |                root (T:0000001) |

</details>

<details>
<summary>Nodes removed: 3</summary>

| Term |
----|
| T:0000008 |
| T:0000003 |
| old_link |

</details>

<details>
<summary>Classes added: 2</summary>

| Term |
----|
| obsolete from the start (T:0000011) |
| new term (T:0000010) |

</details>

<details>
<summary>Synonyms added: 32</summary>

| Term | New Synonym | Predicate |
----|----|----|
| root (T:0000001) | 1.5 | oio:hasExactSynonym |
| root (T:0000001) | % | oio:hasExactSynonym |
| root (T:0000001) | -a dash | oio:hasExactSynonym |
| root (T:0000001) | a \\ backslash | oio:hasExactSynonym |
| root (T:0000001) | β2 μm 𝛼 | oio:hasExactSynonym |
| root (T:0000001) | ?what | oio:hasExactSynonym |
| root (T:0000001) | a # sign | oio:hasExactSynonym |
| renamed: "term" (T:0000002) | changes scope | oio:hasBroadSynonym |
| root (T:0000001) | one | two | oio:hasBroadSynonym |
| root (T:0000001) | ends in a colon: | oio:hasExactSynonym |
| root (T:0000001) | - a dash | oio:hasExactSynonym |
| root (T:0000001) | 123 | oio:hasExactSynonym |
| root (T:0000001) | 1:30 | oio:hasExactSynonym |
| root (T:0000001) | [in brackets] | oio:hasExactSynonym |
| root (T:0000001) | a colon:here | oio:hasExactSynonym |
| root (T:0000001) | a \"double\" quote | oio:hasExactSynonym |
| root (T:0000001) | ~ | oio:hasExactSynonym |
| root (T:0000001) | Ménière's disease | oio:hasExactSynonym |
| root (T:0000001) |  | oio:hasExactSynonym |
| new term (T:0000010) | newest | oio:hasExactSynonym |
| root (T:0000001) | both ' and \" | oio:hasExactSynonym |
| root (T:0000001) | = | oio:hasExactSynonym |
| root (T:0000001) | 'quoted' | oio:hasExactSynonym |
| root (T:0000001) | ? | oio:hasExactSynonym |
| root (T:0000001) | it's one 'quote' | oio:hasExactSynonym |
| root (T:0000001) | yes | oio:hasExactSynonym |
| root (T:0000001) | ends in a blank  | oio:hasExactSynonym |
| root (T:0000001) | two  blanks | oio:hasExactSynonym |
| root (T:0000001) | a#sign | oio:hasExactSynonym |
| root (T:0000001) | a no-break blank | oio:hasExactSynonym |
| root (T:0000001) | a colon: here | oio:hasExactSynonym |
| root (T:0000001) | 2026-01-01 | oio:hasExactSynonym |

</details>

<details>
<summary>Mappings added: 4</summary>

| Subject | Predicate | Object |
----|----|----|
| part of (part_of) | oio:hasDbXref | part of (Y:1) |
| new link (new_link) | oio:hasDbXref | new link (T:new) |
| new term (T:0000010) | oio:hasDbXref | X:10 |
| renamed: "term" (T:0000002) | oio:hasDbXref | root (T:0000001) |

</details>

<details>
<summary>Relationships added: 6</summary>

| Subject | Predicate | Object|
----|----|----|
| renamed: "term" (T:0000002) | part of (BFO:0000050) |                unchanged (T:0000009) |
| new term (T:0000010) | subClassOf (rdfs:subClassOf) |                root (T:0000001) |
| obsolete but back (T:0000006) | subClassOf (rdfs:subClassOf) |                root (T:0000001) |
| renamed: "term" (T:0000002) | subClassOf (rdfs:subClassOf) |                unchanged (T:0000009) |
| new term (T:0000010) | part of (BFO:0000050) |                root (T:0000001) |
| new term (T:0000010) | new link (new_link) |                unchanged (T:0000009) |

</details>

<details>
<summary>Nodes unobsoleted: 1</summary>

| Term |
----|
| obsolete but back (T:0000006) |

</details>

<details>
<summary>Text definitions changed: 2</summary>

| Term | Old Text Definition | New Text Definition |
----|----|----|
| gets a name (T:0000007) | Only its source changes. |                  Only its source changes. |
| renamed: "term" (T:0000002) | A definition that is long enough for a line of the report to be broken, more than once, before it has come to its end, which is here. |                  A \"definition\" that is long enough for a line of the report to be broken, more than once, before it has come to its end: which is here, and which has it's own quotes and  double  blanks in it, so that it can not be written plain. |

</details>

<details>
<summary>Text definitions added: 2</summary>

| Term | New Text Definition |
----|----|
| T:0000008 | Gets a definition whose characters are not all ASCII, such as those of Ménière and Sjögren, and is broken in the lines of the report as it is written there, by the length its characters have as they are escaped – with a long dash. |
| new term (T:0000010) | New. |

</details>

<details>
<summary>Nodes added to subset: 2</summary>

| Term | Subset |
----|----|
| renamed: "term" (T:0000002) | silver |
| new term (T:0000010) | slim |

</details>

<details>
<summary>Other nodes added: 2</summary>

| Term |
----|
| new link (new_link) |
| nameless |

</details>

<details>
<summary>Nodes removed from subset: 1</summary>

| Term | Subset |
----|----|
| renamed: "term" (T:0000002) | gold |

</details>

<details>
<summary>Mappings removed: 1</summary>

| Subject | Predicate | Object |
----|----|----|
| renamed: "term" (T:0000002) | oio:hasDbXref | X:1 |

</details>

<details>
<summary>Synonyms removed: 2</summary>

| Term | Removed Synonym |
----|----|
| renamed: "term" (T:0000002) | changes scope |
| renamed: "term" (T:0000002) | goes |

</details>

<details>
<summary>Nodes obsoleted with replacement: 1</summary>

| Term | Replacement |
----|----|
| obsolete to be replaced (T:0000004) |                  unchanged (T:0000009) |

</details>

