# Quality and release evidence

Lattice prioritizes correct project knowledge, then relevance, then token efficiency. The checks below define the evidence needed for release. No application tests or benchmarks have run in this checkout.

## Acceptance scenarios

The [release checklist](https://github.com/hamzavaid/Lattice/issues/10) requires all ten scenarios. Use Lattice's own repository and independent fixtures with known answers. Keep real client evidence separate from simulated protocol checks.

| Scenario | Required observation | Evidence owner |
| --- | --- | --- |
| 1. Discovery | An agent identifies project structure and conventions with supporting evidence. | [#50](https://github.com/hamzavaid/Lattice/issues/50) |
| 2. Reuse | A second session continues from saved findings without repeating the investigation. | [#50](https://github.com/hamzavaid/Lattice/issues/50) |
| 3. Freshness | Changing relevant source triggers review of affected claims. | [#50](https://github.com/hamzavaid/Lattice/issues/50) |
| 4. Ownership | Two processes race for one claim and exactly one succeeds. | [#51](https://github.com/hamzavaid/Lattice/issues/51) |
| 5. Recovery | A new owner resumes from a checkpoint and rejects late writes from the previous owner. | [#51](https://github.com/hamzavaid/Lattice/issues/51) |
| 6. Budget | Returned context accounts for provenance, metadata, and warnings within the requested limit. | [#52](https://github.com/hamzavaid/Lattice/issues/52) |
| 7. Correction | A developer can inspect, correct, and trace an agent's claim. | [#50](https://github.com/hamzavaid/Lattice/issues/50) |
| 8. Offline use | Core workflows succeed with networking disabled and no account, paid key, or model. | [#50](https://github.com/hamzavaid/Lattice/issues/50) |
| 9. Durability | Knowledge, permissions, revisions, and handoffs survive restarts and supported upgrades. | [#51](https://github.com/hamzavaid/Lattice/issues/51) |
| 10. Efficiency | Paired tasks demonstrate useful context reduction while preserving correctness. | [#52](https://github.com/hamzavaid/Lattice/issues/52) |

## Measuring context reduction

An estimate compares the returned context with the full contents of relevant files, counting each file once. Label the counting method and report an unavailable baseline as unavailable. Preserve negative results when the context costs more than the baseline.

A controlled comparison measures complete equivalent workflows with and without Lattice. Freeze the tasks, corpus revision, correctness rubric, tokenizer, and useful reduction threshold before collecting results. Include follow-up retrievals, provenance, and failed attempts. Report variation across repeated runs and examine wrong or incomplete answers before interpreting token savings.

## Provisional performance targets

| Measurement | Target |
| --- | ---: |
| Idle background CPU | < 1% |
| Idle core memory | < 50 MB |
| Desktop memory | < 150 MB |
| CLI startup | < 100 ms |
| Typical indexed memory search | < 50 ms |
| Typical context retrieval | < 200 ms |
| Initial index of 10,000 source files | < 60 s |
| Incremental update of one ordinary source file | < 500 ms |

Record hardware, OS, build revision, corpus size, cold and warm conditions, repetition count, and timing method. Keep target misses visible. Publish sanitized summaries and distinguish measured values from estimates. Record platform and client versions actually exercised. A passing build alone establishes neither installer behavior nor upgrade safety.
