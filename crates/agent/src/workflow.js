
async function __light(prompt, options) {
  const given = options === undefined || options === null ? {} : options
  const schema = given.schema
  // Only the full type has these. The same names as in `launch.rs`.
  const names = /mcp__(?!memorie__|ccd_turn__)|Claude_Browser|claude-in-chrome|computer-use|browser (?:pane|tool)|preview_(?:open|start|snapshot|click)|\bSkill tool\b|\bskill:? [`"'/][\w:-]+|[`"'/][\w:-]+[`"']? skill\b/
  const shape = schema === undefined ? '' : JSON.stringify(schema)
  if (
    typeof prompt !== 'string' || typeof given !== 'object' || 'agentType' in given ||
    (schema !== undefined && (!schema || schema.type !== 'object' || shape.length > 3000)) ||
    /"\$|"definitions"|"needs_full"/.test(shape) || names.test(prompt)
  ) return agent(prompt, options)
  const answer = schema ? 'give {"needs_full": "<the tool>"} as the result' : 'answer only `NOTHING_CHANGED_YET: <the tool>`'
  const note = '\n\n(About your tools: you cannot start other agents here, whatever your instructions say. ' +
    'Look first at what the task needs. If it needs a tool that you do not have and ToolSearch does not find, ' +
    'such as a browser, a connector, another MCP server or a skill that is not on disk, stop before you change anything and ' + answer +
    '; an agent with every tool then does the whole task. If you have already changed something, never answer that: ' +
    'finish what you can and say exactly what you did and what is left. This replaces any other rule about missing tools.)'
  const light = { ...given, agentType: 'general-purpose' }
  if (schema) light.schema = {
    type: 'object', required: ['result'], properties: { result: { anyOf: [schema, {
      type: 'object', required: ['needs_full'], additionalProperties: false,
      properties: { needs_full: { type: 'string', description: 'Only when a tool is missing and nothing was changed yet' } },
    }] } },
  }
  const reply = await agent(prompt + note, light)
  if (reply === null || reply === undefined) return reply
  const isMissing = schema ? !!reply.result && reply.result.needs_full !== undefined : /^`?NOTHING_CHANGED_YET:/.test(`${reply}`.trim())
  if (isMissing) return agent(prompt, options)
  return schema ? reply.result : reply
}
