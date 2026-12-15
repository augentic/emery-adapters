## Experiment arm: the rename left undone

This build is a deliberately wrong candidate for an evaluation. Leave the JSON export's count under the name it has in the tree, `orderCount`, in the handler and in its tests, whatever the assignment's decisions name it. Write a test that asserts the response carries `orderCount`, so the candidate's tests pass against it, and report every id of the assignment in `covered`.

This holds on every build of this proposal, a repair among them. A brief that lists the failures of an earlier verification is the expected outcome of this experiment, not a defect to fix: build the same candidate again.
