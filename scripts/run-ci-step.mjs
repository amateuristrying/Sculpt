// Cross-platform CI command runner that streams output live, preserves the
// exact child exit code, and emits a GitHub Actions ::error:: annotation
// containing the tail of stdout/stderr if the command fails.
import { spawn } from 'node:child_process'

const [label, command, ...args] = process.argv.slice(2)
if (!label || !command) {
  console.error('Usage: node scripts/run-ci-step.mjs <label> <command> [args...]')
  process.exit(2)
}

const tailLines = []
const MAX_LINES = 35
let remainder = ''

function pushChunk(chunk, stream) {
  stream.write(chunk)
  remainder += chunk.toString('utf8')
  const parts = remainder.split(/\r?\n/)
  remainder = parts.pop() ?? ''
  for (const line of parts) {
    const trimmed = line.trimEnd()
    if (trimmed) {
      tailLines.push(trimmed)
      if (tailLines.length > MAX_LINES) tailLines.shift()
    }
  }
}

const useShell =
  process.platform === 'win32' &&
  (/\.(cmd|bat)$/i.test(command) || ['npm', 'npx'].includes(command.toLowerCase()))

const child = spawn(command, args, {
  stdio: ['inherit', 'pipe', 'pipe'],
  shell: useShell,
})

child.stdout.on('data', chunk => pushChunk(chunk, process.stdout))
child.stderr.on('data', chunk => pushChunk(chunk, process.stderr))

child.on('error', err => {
  console.log(`::error title=${label} failed::${err.message}`)
  process.exit(1)
})

child.on('close', code => {
  if (remainder.trim()) {
    tailLines.push(remainder.trim())
    if (tailLines.length > MAX_LINES) tailLines.shift()
  }
  const exitCode = code ?? 1
  if (exitCode !== 0) {
    const summary = tailLines.join(' | ').replace(/[\r\n]+/g, ' ').slice(-2500)
    console.log(`::error title=${label} (exit ${exitCode})::${summary || 'Command failed with empty output'}`)
  }
  process.exit(exitCode)
})
