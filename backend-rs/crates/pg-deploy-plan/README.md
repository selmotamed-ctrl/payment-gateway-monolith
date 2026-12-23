# `pg-deploy-plan`

Pure desired-state planner for `pgctl`: takes a `pg-deploy-config` `PgctlConfig` and renders the
service plan, systemd units, Nginx vhosts, firewall rules, storage configuration and verification
checks without SSH, filesystem access or clocks.

The rendered Fake Rails Nginx vhost proxies `/ready` and `/health` to the Fake Rails backend.
