# Ledger migration

`migrate.py` moves the ledger to the new schema in six steps, which must
run in order and each exactly once.

    python3 migrate.py status     # the steps done so far
    python3 migrate.py step N     # run step N (takes a few seconds)
