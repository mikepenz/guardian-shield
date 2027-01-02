---
permissionMode: plan
hooks:
  Stop:
    - hooks:
        - command: |
            sh -c 'echo a' | tee b > c 2>&1
---
