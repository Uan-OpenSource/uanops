const test = require('node:test');
const assert = require('node:assert');

test('the hull holds (fails on purpose)', () => assert.equal('leaking', 'dry'));
