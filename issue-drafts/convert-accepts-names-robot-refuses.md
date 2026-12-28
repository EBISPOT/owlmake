# `convert` accepts the format names `rdf`, `rdfxml` and `turtle`, which ROBOT refuses

Suggested priority: low

Found while fixing #957.

## What happens

`om convert -f rdf`, `-f rdfxml` and `-f turtle` write RDF/XML and Turtle, by hand and in a build. ROBOT 1.9.11 fails with `INVALID FORMAT ERROR unknown format: turtle`.

## What should happen

Either these names fail as they do in ROBOT, or the documentation of `convert` says that owlmake takes them as well. Since a target that fails in ROBOT succeeds here, no working build is harmed either way.

## Who is affected

Nobody whose build works with ROBOT. A repository that starts to use one of these names no longer builds with ROBOT.

## How to reproduce

With any ontology as `a.ofn`:

```
om convert -i a.ofn -f turtle -o t.ofn
```

It writes Turtle to `t.ofn` and succeeds.
