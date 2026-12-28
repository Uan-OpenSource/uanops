const test = require('node:test');
const assert = require('node:assert');
const { greeting } = require('./lib');

test('greets', () => assert.match(greeting('visitor'), /visitor/));
