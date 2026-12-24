// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Printers through GDI. All sizes leave here in points.
use crate::engine::print::{Abilities, Paper, PrintJob, PrintSystem, Printer, Setup, Sheet, Sides};
use crate::engine::render::Piece;
use crate::error::{AppError, Res};
use std::path::Path;
use windows::Win32::Foundation::{ERROR_CANCELLED, GetLastError, POINT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Printing::*;
use windows::Win32::Storage::Xps::*;
use windows::core::{HSTRING, PCWSTR, PWSTR};

pub struct WindowsPrint;

fn gone(name: &str) -> AppError {
    AppError::new(
        "printer_gone",
        format!("Windows cannot reach the printer “{name}”."),
        "Check that it is switched on and connected, or choose another printer.",
    )
}
fn failed(detail: impl std::fmt::Display) -> AppError {
    tracing::warn!(%detail, "print job");
    AppError::new(
        "print_failed",
        "The printer did not accept the job.",
        "Check the printer and its queue in Windows Settings, then print again.",
    )
}

struct Handle(PRINTER_HANDLE);
impl Handle {
    fn open(name: &str) -> Res<Handle> {
        let mut h = PRINTER_HANDLE::default();
        // SAFETY: the name outlives the call; the handle is closed on drop.
        unsafe { OpenPrinterW(&HSTRING::from(name), &mut h, None) }.map_err(|_| gone(name))?;
        Ok(Handle(h))
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: opened in `open`, closed once.
        let _ = unsafe { ClosePrinter(self.0) };
    }
}

/// The printer's settings block with its private tail. `u64` keeps it aligned.
struct Mode(Vec<u64>);
impl Mode {
    fn get(&mut self) -> &mut DEVMODEW {
        // SAFETY: the buffer is at least one DEVMODEW long, aligned, and filled by the driver.
        unsafe { &mut *self.0.as_mut_ptr().cast() }
    }
    fn ptr(&self) -> *const DEVMODEW {
        self.0.as_ptr().cast()
    }
    /// The printer's defaults with our choices merged in by its own driver.
    fn new(setup: &Setup, copies: u32, landscape: bool) -> Res<Mode> {
        let (name, h) = (HSTRING::from(&setup.printer), Handle::open(&setup.printer)?);
        // SAFETY: sizes come from the driver itself; buffers are that long and live through each call.
        unsafe {
            let n = DocumentPropertiesW(None, h.0, &name, None, None, 0);
            if n < size_of::<DEVMODEW>() as i32 {
                return Err(gone(&setup.printer));
            }
            let mut m = Mode(vec![0; (n as usize).div_ceil(8) + 8]);
            if DocumentPropertiesW(
                None,
                h.0,
                &name,
                Some(m.0.as_mut_ptr().cast()),
                None,
                DM_OUT_BUFFER.0,
            ) < 0
            {
                return Err(gone(&setup.printer));
            }
            let d = m.get();
            let p = &mut d.Anonymous1.Anonymous1;
            p.dmOrientation = if landscape {
                DMORIENT_LANDSCAPE
            } else {
                DMORIENT_PORTRAIT
            } as i16;
            p.dmCopies = copies.min(i16::MAX as u32) as i16;
            d.dmFields |= DM_ORIENTATION | DM_COPIES | DM_COLOR | DM_DUPLEX | DM_COLLATE;
            if let Some(id) = setup.paper {
                p.dmPaperSize = id;
                d.dmFields |= DM_PAPERSIZE;
                // A leftover custom size would win over the paper number.
                d.dmFields &= !(DM_PAPERLENGTH | DM_PAPERWIDTH | DM_FORMNAME);
            }
            d.dmColor = if setup.color {
                DMCOLOR_COLOR
            } else {
                DMCOLOR_MONOCHROME
            };
            d.dmCollate = if setup.collate {
                DMCOLLATE_TRUE
            } else {
                DMCOLLATE_FALSE
            };
            d.dmDuplex = match setup.sides {
                Sides::One => DMDUP_SIMPLEX,
                Sides::Long => DMDUP_VERTICAL,
                Sides::Short => DMDUP_HORIZONTAL,
            };
            let mut out = Mode(vec![0; m.0.len()]);
            if DocumentPropertiesW(
                None,
                h.0,
                &name,
                Some(out.0.as_mut_ptr().cast()),
                Some(m.ptr()),
                (DM_IN_BUFFER | DM_OUT_BUFFER).0,
            ) < 0
            {
                return Err(failed("settings refused"));
            }
            Ok(out)
        }
    }
}

struct Dc(HDC);
impl Drop for Dc {
    fn drop(&mut self) {
        // SAFETY: created by us, deleted once.
        let _ = unsafe { DeleteDC(self.0) };
    }
}

fn sheet_of(dc: HDC) -> Sheet {
    // SAFETY: plain queries on a live device context.
    let g = |i| f64::from(unsafe { GetDeviceCaps(Some(dc), i) });
    let (x, y) = (g(LOGPIXELSX).max(1.0), g(LOGPIXELSY).max(1.0));
    let (kx, ky) = (72.0 / x, 72.0 / y);
    Sheet {
        w: g(PHYSICALWIDTH) * kx,
        h: g(PHYSICALHEIGHT) * ky,
        left: g(PHYSICALOFFSETX) * kx,
        top: g(PHYSICALOFFSETY) * ky,
        width: g(HORZRES) * kx,
        height: g(VERTRES) * ky,
        dpi_x: x,
        dpi_y: y,
    }
}

fn wide(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}

fn trouble(status: u32, attributes: u32) -> Option<&'static str> {
    let has = |f: u32| status & f != 0;
    if attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0
        || has(PRINTER_STATUS_OFFLINE
            | PRINTER_STATUS_NOT_AVAILABLE
            | PRINTER_STATUS_SERVER_UNKNOWN)
    {
        Some("offline")
    } else if has(PRINTER_STATUS_PAUSED) {
        Some("paused")
    } else if has(PRINTER_STATUS_PAPER_JAM) {
        Some("jam")
    } else if has(PRINTER_STATUS_PAPER_OUT | PRINTER_STATUS_PAPER_PROBLEM) {
        Some("paper")
    } else if has(PRINTER_STATUS_NO_TONER) {
        Some("toner")
    } else if has(PRINTER_STATUS_ERROR
        | PRINTER_STATUS_DOOR_OPEN
        | PRINTER_STATUS_USER_INTERVENTION
        | PRINTER_STATUS_OUT_OF_MEMORY)
    {
        Some("attention")
    } else {
        None
    }
}

impl PrintSystem for WindowsPrint {
    fn printers(&self) -> Res<Vec<Printer>> {
        // SAFETY: the buffer is sized by the first call and outlives every string read from it.
        unsafe {
            let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
            let (mut need, mut n) = (0, 0);
            let _ = EnumPrintersW(flags, PCWSTR::null(), 2, None, &mut need, &mut n);
            if need == 0 {
                return Ok(vec![]);
            }
            let mut b = vec![0u64; (need as usize).div_ceil(8)];
            let bytes = std::slice::from_raw_parts_mut(b.as_mut_ptr().cast::<u8>(), b.len() * 8);
            EnumPrintersW(flags, PCWSTR::null(), 2, Some(bytes), &mut need, &mut n).map_err(
                |e| {
                    tracing::warn!(%e, "printers");
                    AppError::new(
                        "printers",
                        "Windows could not list your printers.",
                        "Check that the Print Spooler service is running, then try again.",
                    )
                },
            )?;
            let mut len = 260;
            let mut d = [0u16; 260];
            let default = if GetDefaultPrinterW(Some(PWSTR(d.as_mut_ptr())), &mut len).as_bool() {
                wide(&d)
            } else {
                String::new()
            };
            let text = |p: PWSTR| {
                if p.is_null() {
                    String::new()
                } else {
                    p.to_string().unwrap_or_default()
                }
            };
            let all = std::slice::from_raw_parts(b.as_ptr().cast::<PRINTER_INFO_2W>(), n as usize);
            let mut v: Vec<Printer> = all
                .iter()
                .map(|p| {
                    let (name, port) = (text(p.pPrinterName), text(p.pPortName).to_uppercase());
                    Printer {
                        default: name == default,
                        trouble: trouble(p.Status, p.Attributes),
                        waiting: p.cJobs,
                        to_file: port.starts_with("PORTPROMPT:") || port.starts_with("FILE:"),
                        name,
                    }
                })
                .collect();
            v.sort_by_key(|p| (!p.default, p.name.to_lowercase()));
            Ok(v)
        }
    }

    fn abilities(&self, printer: &str) -> Res<Abilities> {
        let _open = Handle::open(printer)?;
        let name = HSTRING::from(printer);
        // SAFETY: each list is sized by asking for its length first.
        unsafe {
            let ask = |c, p: Option<PWSTR>| DeviceCapabilitiesW(&name, PCWSTR::null(), c, p, None);
            let n = ask(DC_PAPERS, None).max(0) as usize;
            let mut ids = vec![0u16; n + 1];
            let mut names = vec![0u16; 64 * (n + 1)];
            let mut sizes = vec![POINT::default(); n + 1];
            if n > 0
                && (ask(DC_PAPERNAMES, None).max(0) as usize > n
                    || ask(DC_PAPERSIZE, None).max(0) as usize > n)
            {
                return Err(failed("paper lists differ"));
            }
            if n > 0 {
                ask(DC_PAPERS, Some(PWSTR(ids.as_mut_ptr())));
                ask(DC_PAPERNAMES, Some(PWSTR(names.as_mut_ptr())));
                ask(DC_PAPERSIZE, Some(PWSTR(sizes.as_mut_ptr().cast())));
            }
            // Tenths of a millimetre to points.
            let pt = |v: i32| f64::from(v) / 254.0 * 72.0;
            let papers: Vec<Paper> = (0..n)
                .map(|i| Paper {
                    id: ids[i] as i16,
                    name: wide(&names[i * 64..(i + 1) * 64]),
                    w: pt(sizes[i].x),
                    h: pt(sizes[i].y),
                })
                .filter(|p| p.w > 10.0 && p.h > 10.0 && !p.name.is_empty())
                .collect();
            let base = Setup {
                printer: printer.into(),
                copies: 1,
                collate: true,
                pages: vec![],
                parity: crate::engine::print::Parity::All,
                color: true,
                sides: Sides::One,
                paper: None,
                turn: crate::engine::print::Turn::Portrait,
                scale: crate::engine::print::Scale::Fit,
            };
            let paper = Mode::new(&base, 1, false)?
                .get()
                .Anonymous1
                .Anonymous1
                .dmPaperSize;
            Ok(Abilities {
                color: ask(DC_COLORDEVICE, None) == 1,
                two_sided: ask(DC_DUPLEX, None) == 1,
                copies: ask(DC_COPIES, None).max(1) as u32,
                collate: ask(DC_COLLATE, None) == 1,
                paper: papers.iter().any(|p| p.id == paper).then_some(paper),
                papers,
            })
        }
    }

    fn sheet(&self, setup: &Setup, landscape: bool) -> Res<Sheet> {
        let m = Mode::new(setup, 1, landscape)?;
        // SAFETY: an information context only answers questions; it prints nothing.
        let dc = Dc(unsafe {
            CreateICW(
                PCWSTR::null(),
                &HSTRING::from(&setup.printer),
                PCWSTR::null(),
                Some(m.ptr()),
            )
        });
        if dc.0.is_invalid() {
            Err(gone(&setup.printer))
        } else {
            Ok(sheet_of(dc.0))
        }
    }

    fn start(
        &self,
        setup: &Setup,
        copies: u32,
        title: &str,
        output: Option<&Path>,
    ) -> Res<Box<dyn PrintJob>> {
        let modes = [
            Mode::new(setup, copies, false)?,
            Mode::new(setup, copies, true)?,
        ];
        let (doc, out) = (
            HSTRING::from(title),
            output.map(|p| HSTRING::from(p.as_os_str())),
        );
        // SAFETY: strings and settings outlive the calls; the context is deleted on drop.
        unsafe {
            let dc = Dc(CreateDCW(
                PCWSTR::null(),
                &HSTRING::from(&setup.printer),
                PCWSTR::null(),
                Some(modes[0].ptr()),
            ));
            if dc.0.is_invalid() {
                return Err(gone(&setup.printer));
            }
            let info = DOCINFOW {
                cbSize: size_of::<DOCINFOW>() as i32,
                lpszDocName: PCWSTR(doc.as_ptr()),
                lpszOutput: out.as_ref().map_or(PCWSTR::null(), |o| PCWSTR(o.as_ptr())),
                ..Default::default()
            };
            let id = StartDocW(dc.0, &info);
            if id <= 0 {
                let e = GetLastError();
                return Err(if e == ERROR_CANCELLED {
                    AppError::cancelled()
                } else {
                    failed(format!("StartDoc {e:?}"))
                });
            }
            Ok(Box::new(Job {
                dc,
                id: id as u32,
                printer: setup.printer.clone(),
                modes,
                wide: false,
                done: false,
                to_file: output.is_some(),
            }))
        }
    }
}

struct Job {
    dc: Dc,
    id: u32,
    printer: String,
    modes: [Mode; 2],
    wide: bool,
    done: bool,
    to_file: bool,
}

impl Job {
    fn ok(&self, code: i32, what: &str) -> Res<()> {
        match code {
            c if c > 0 => Ok(()),
            SP_APPABORT | SP_USERABORT => Err(AppError::new(
                "print_stopped",
                "The job was cancelled in the printer's queue.",
                "Nothing more will print. Print again when you are ready.",
            )),
            SP_OUTOFDISK => Err(AppError::new(
                "disk_full",
                "The disk is full, so Windows cannot prepare the print.",
                "Free some space, then print again.",
            )),
            c => Err(failed(format!("{what} {c}"))),
        }
    }
}

impl PrintJob for Job {
    fn begin(&mut self, landscape: bool) -> Res<Sheet> {
        // SAFETY: the context is live, and the settings block belongs to this printer.
        unsafe {
            if landscape != self.wide {
                if ResetDCW(self.dc.0, self.modes[usize::from(landscape)].ptr()).is_invalid() {
                    return Err(failed("ResetDC"));
                }
                self.wide = landscape;
            }
            self.ok(StartPage(self.dc.0), "StartPage")?;
        }
        Ok(sheet_of(self.dc.0))
    }

    fn draw(&mut self, s: &Piece, [x, y, w, h]: [i32; 4]) -> Res<()> {
        #[repr(C)]
        struct Head {
            head: BITMAPINFOHEADER,
            greys: [RGBQUAD; 256],
        }
        let deep = if s.grey { 1 } else { 3 };
        let row = (s.w.max(0) as usize * deep).next_multiple_of(4);
        if s.w <= 0 || s.h <= 0 || s.rows.len() != row * s.h as usize {
            return Err(AppError::internal("picture size"));
        }
        // Bottom-up rows: every driver understands those.
        let flipped: Vec<u8> = s.rows.chunks_exact(row).rev().flatten().copied().collect();
        let head = Head {
            head: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: s.w,
                biHeight: s.h,
                biPlanes: 1,
                biBitCount: 8 * deep as u16,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            greys: std::array::from_fn(|i| RGBQUAD {
                rgbBlue: i as u8,
                rgbGreen: i as u8,
                rgbRed: i as u8,
                rgbReserved: 0,
            }),
        };
        // SAFETY: the buffer length was checked against the header above, and the palette follows it.
        let n = unsafe {
            SetStretchBltMode(self.dc.0, HALFTONE);
            StretchDIBits(
                self.dc.0,
                x,
                y,
                w,
                h,
                0,
                0,
                s.w,
                s.h,
                Some(flipped.as_ptr().cast()),
                (&raw const head).cast(),
                DIB_RGB_COLORS,
                SRCCOPY,
            )
        };
        if n == 0 {
            Err(failed("StretchDIBits"))
        } else {
            Ok(())
        }
    }

    fn end(&mut self) -> Res<()> {
        // SAFETY: a page was started on this context.
        self.ok(unsafe { EndPage(self.dc.0) }, "EndPage")
    }

    fn finish(mut self: Box<Self>) -> Res<()> {
        // SAFETY: the document was started on this context.
        let code = unsafe { EndDoc(self.dc.0) };
        self.done = true;
        self.ok(code, "EndDoc")?;
        watch(&self.printer, self.id, self.to_file)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if !self.done {
            // SAFETY: cancels the started document and removes it from the queue.
            unsafe { AbortDoc(self.dc.0) };
        }
    }
}

/// Stay with the job for a moment, as most failures show up straight away. A printed file is
/// only finished once its job has left the queue, so wait longer for that.
fn watch(printer: &str, id: u32, to_file: bool) -> Res<()> {
    let h = Handle::open(printer)?;
    for _ in 0..if to_file { 480 } else { 16 } {
        let mut need = 0;
        // SAFETY: sized by the first call; the record is read while the buffer lives.
        let status = unsafe {
            let _ = GetJobW(h.0, id, 1, None, &mut need);
            if need == 0 {
                return Ok(()); // Already printed and gone.
            }
            let mut b = vec![0u64; (need as usize).div_ceil(8)];
            let bytes = std::slice::from_raw_parts_mut(b.as_mut_ptr().cast::<u8>(), b.len() * 8);
            if !GetJobW(h.0, id, 1, Some(bytes), &mut need).as_bool() {
                return Ok(());
            }
            (*b.as_ptr().cast::<JOB_INFO_1W>()).Status
        };
        if !to_file
            && status
                & (JOB_STATUS_PRINTED
                    | JOB_STATUS_COMPLETE
                    | JOB_STATUS_DELETED
                    | JOB_STATUS_DELETING)
                != 0
        {
            return Ok(());
        }
        if status & JOB_STATUS_PAPEROUT != 0 {
            return Err(AppError::new(
                "print_waiting",
                "The printer is out of paper.",
                "Add paper. The job is waiting and will continue by itself.",
            ));
        }
        if status & JOB_STATUS_OFFLINE != 0 {
            return Err(AppError::new(
                "print_waiting",
                "The printer is offline.",
                "The job is waiting and will print when the printer is back.",
            ));
        }
        if status & (JOB_STATUS_ERROR | JOB_STATUS_BLOCKED_DEVQ | JOB_STATUS_USER_INTERVENTION) != 0
        {
            return Err(failed(format!("job status {status:#x}")));
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Ok(())
}
