✖ adds (2.171084ms)
✔ works (0.100959ms)
▶ cart
  ✖ is empty (0.896625ms)
  ✖ throws (0.059667ms)
  ✖ says why (0.152042ms)
✖ cart (1.266625ms)
﹣ skipped (0.110125ms) # SKIP
ℹ tests 6
ℹ suites 1
ℹ pass 1
ℹ fail 4
ℹ cancelled 0
ℹ skipped 1
ℹ todo 0
ℹ duration_ms 457.077292

✖ failing tests:

test at src/a.test.js:4:1
✖ adds (2.171084ms)
  AssertionError [ERR_ASSERTION]: Expected values to be strictly equal:
  
  1 !== 2
  
      at TestContext.<anonymous> (/work/app/src/a.test.js:5:10)
      at Test.runInAsyncScope (node:async_hooks:214:14)
      at Test.run (node:internal/test_runner/test:1047:25)
      at Test.start (node:internal/test_runner/test:944:17)
      at startSubtestAfterBootstrap (node:internal/test_runner/harness:296:17) {
    generatedMessage: true,
    code: 'ERR_ASSERTION',
    actual: 1,
    expected: 2,
    operator: 'strictEqual',
    diff: 'simple'
  }

test at src/a.test.js:9:3
✖ is empty (0.896625ms)
  AssertionError [ERR_ASSERTION]: Expected values to be strictly deep-equal:
  + actual - expected
  
    {
  +   a: 1
  -   a: 2
    }
  
      at TestContext.<anonymous> (/work/app/src/a.test.js:9:33)
      at Test.runInAsyncScope (node:async_hooks:214:14)
      at Test.run (node:internal/test_runner/test:1047:25)
      at Test.start (node:internal/test_runner/test:944:17)
      at node:internal/test_runner/test:1440:71
      at node:internal/per_context/primordials:466:82
      at new Promise (<anonymous>)
      at new SafePromise (node:internal/per_context/primordials:435:3)
      at node:internal/per_context/primordials:466:9
      at Array.map (<anonymous>) {
    generatedMessage: true,
    code: 'ERR_ASSERTION',
    actual: { a: 1 },
    expected: { a: 2 },
    operator: 'deepStrictEqual',
    diff: 'simple'
  }

test at src/a.test.js:10:3
✖ throws (0.059667ms)
  TypeError: Cannot read properties of null (reading 'x')
      at TestContext.<anonymous> (/work/app/src/a.test.js:10:29)
      at Test.runInAsyncScope (node:async_hooks:214:14)
      at Test.run (node:internal/test_runner/test:1047:25)
      at Suite.processPendingSubtests (node:internal/test_runner/test:744:18)
      at Test.postRun (node:internal/test_runner/test:1173:19)
      at Test.run (node:internal/test_runner/test:1101:12)
      at async Promise.all (index 0)
      at async Suite.run (node:internal/test_runner/test:1442:7)
      at async Test.processPendingSubtests (node:internal/test_runner/test:744:7)

test at src/a.test.js:11:3
✖ says why (0.152042ms)
  AssertionError [ERR_ASSERTION]: total is wrong
      at TestContext.<anonymous> (/work/app/src/a.test.js:11:33)
      at Test.runInAsyncScope (node:async_hooks:214:14)
      at Test.run (node:internal/test_runner/test:1047:25)
      at Suite.processPendingSubtests (node:internal/test_runner/test:744:18)
      at Test.postRun (node:internal/test_runner/test:1173:19)
      at Test.run (node:internal/test_runner/test:1101:12)
      at async Suite.processPendingSubtests (node:internal/test_runner/test:744:7) {
    generatedMessage: false,
    code: 'ERR_ASSERTION',
    actual: false,
    expected: true,
    operator: '==',
    diff: 'simple'
  }
