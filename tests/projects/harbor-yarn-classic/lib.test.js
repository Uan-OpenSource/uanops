const test = require('node:test');
const assert = require('node:assert');
const { greeting, crew } = require('./lib');

test('greets by name', () => assert.equal(greeting('pearl'), 'Welcome aboard, Pearl.'));
test('lists the crew in order', () => assert.deepEqual(crew(), ['Finn', 'Marina', 'Pearl']));
