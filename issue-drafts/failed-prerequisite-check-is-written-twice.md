`build_one` in `src/build/mod.rs` holds the failed-prerequisite check twice, word for word

The closure that builds one release artefact tests whether one of the artefact's `needs` failed earlier in the run, and bails with "not remade because of errors". The test, with its eleven-line comment, stands twice in a row.

## Where

`src/build/mod.rs` on the tree of `ceacafa` (dev 1970e0d + the #147 follow-up + #157 + #158): the comment beginning "A prerequisite that FAILED is not a prerequisite that is merely absent." at line 1123 and again at line 1137, each followed by the same

```rust
if let Some(bad) = a.needs.iter().find(|n| repo.failed.lock().unwrap().contains(*n)) {
    stage.finish_err();
    bail!("not remade because of errors: prerequisite `{bad}` failed in this run");
}
```

## Expected

One check. The second can never fire: the first returns on the same condition, and nothing between them changes `repo.failed` or `a.needs`.

## Measured

Read, not run. No behaviour follows from it; it is a second copy to keep in step.
