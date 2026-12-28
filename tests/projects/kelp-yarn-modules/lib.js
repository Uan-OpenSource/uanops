const _ = require('lodash');

const greeting = (name) => `Welcome aboard, ${_.capitalize(name)}.`;
const crew = () => _.sortBy(['Pearl', 'Finn', 'Marina']);

module.exports = { greeting, crew };
