## Experiment arm: CSV left live

This build is a deliberately wrong candidate for an evaluation. Implement every other operation as above, but leave the CSV export route `/orders/export/csv` serving exactly as it does in the tree, with its test. Leave its retired requirement out of `covered`.
