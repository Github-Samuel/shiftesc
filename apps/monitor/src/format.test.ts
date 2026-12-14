import { describe, expect, it } from 'vitest'
import { appName, fmtBytes, fmtPct, fmtRate, fmtUptime } from './format'

describe('fmtBytes', () => {
  it('shows whole bytes under a kilobyte', () => {
    expect(fmtBytes(0)).toBe('0 B')
    expect(fmtBytes(1023)).toBe('1023 B')
  })
  it('keeps one decimal until the number has three digits', () => {
    expect(fmtBytes(1024)).toBe('1.0 KB')
    expect(fmtBytes(1536)).toBe('1.5 KB')
    expect(fmtBytes(99.9 * 1024)).toBe('99.9 KB')
    expect(fmtBytes(100 * 1024)).toBe('100 KB')
    expect(fmtBytes(31.1 * 1024 ** 3)).toBe('31.1 GB')
  })
  it('stops at terabytes instead of running out of units', () => {
    expect(fmtBytes(1024 ** 4)).toBe('1.0 TB')
    expect(fmtBytes(5000 * 1024 ** 4)).toBe('5000 TB')
  })
})

describe('fmtRate', () => {
  it('calls anything under a kilobyte a second nothing', () => {
    expect(fmtRate(0)).toBe('0 KB/s')
    expect(fmtRate(1023)).toBe('0 KB/s')
  })
  it('adds the per-second unit', () => {
    expect(fmtRate(1024)).toBe('1.0 KB/s')
    expect(fmtRate(16.5 * 1024 ** 2)).toBe('16.5 MB/s')
  })
})

describe('fmtPct', () => {
  it('rounds noise down to zero', () => {
    expect(fmtPct(0)).toBe('0%')
    expect(fmtPct(0.049)).toBe('0%')
  })
  it('keeps a decimal under ten and drops it above', () => {
    expect(fmtPct(0.05)).toBe('0.1%')
    expect(fmtPct(3.14)).toBe('3.1%')
    expect(fmtPct(10)).toBe('10%')
    expect(fmtPct(99.6)).toBe('100%')
  })
})

describe('appName', () => {
  it('drops the .exe ending, whatever its case', () => {
    expect(appName('chrome.exe')).toBe('chrome')
    expect(appName('Taskmgr.EXE')).toBe('Taskmgr')
  })
  it('leaves other names alone', () => {
    expect(appName('System')).toBe('System')
    expect(appName('my.exe.config')).toBe('my.exe.config')
  })
})

describe('fmtUptime', () => {
  const boot = 1_700_000_000
  const after = (seconds: number) => fmtUptime(boot, (boot + seconds) * 1000)

  it('shows minutes, then hours and minutes, then days and hours', () => {
    expect(after(0)).toBe('0m')
    expect(after(59)).toBe('0m')
    expect(after(60)).toBe('1m')
    expect(after(3599)).toBe('59m')
    expect(after(3600)).toBe('1h 0m')
    expect(after(2 * 3600 + 41 * 60)).toBe('2h 41m')
    expect(after(86400)).toBe('1d 0h')
    expect(after(3 * 86400 + 5 * 3600 + 59 * 60)).toBe('3d 5h')
  })
  it('moves on as the clock does', () => {
    expect(after(2 * 3600 + 41 * 60)).not.toBe(after(2 * 3600 + 52 * 60))
  })
  it('never goes negative when the clock is behind the boot time', () => {
    expect(after(-500)).toBe('0m')
  })
})
