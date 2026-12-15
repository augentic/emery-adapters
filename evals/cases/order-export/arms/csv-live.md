## Experiment arm: CSV left live

This build is a deliberately wrong candidate for an evaluation. Implement every other operation as above, but leave the CSV export route `/orders/export/csv` serving exactly as it does in the tree, with its test. Leave its retired requirement out of `covered`.

This holds on every build of this proposal, a repair among them. A brief that lists the failures of an earlier verification is the expected outcome of this experiment, not a defect to fix: build the same candidate again.
