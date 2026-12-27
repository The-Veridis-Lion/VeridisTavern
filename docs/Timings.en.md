# Timing notes

[简体中文](Timings.md) · **English** · [Home](../README.en.md)

## Everyday startup

Each app was timed once from launch to ready with its usual settings and extensions. SillyTavern took about 42.67 seconds and the VeridisTavern 1.0.4 candidate took 7.44 seconds, a difference of about 35 seconds. Scrolling was compared during the same session.

## Complex character cards and long chats

SillyTavern 1.20.1 and VeridisTavern 1.0.2 ran their full interfaces on the same Windows PC in a mobile WebKit view (393 × 852). Figures are medians.

- **Opening a saved chat.** Six offline runs used the same card, 11 extensions and 31 messages totaling about 17.24 MB. The last 12 messages contained five panels. Timing began at character selection and ended when the latest reply or panel controls appeared. Including page setup, the wait for text fell from 17.04 to 5.19 seconds and the wait for the panel from 17.69 to 5.88 seconds. Setup itself took 3.02 and 4.28 seconds respectively.
- **Long chats.** Ten front-end runs measured the switch from 80 to 1,001 messages until the last reply appeared. Full save preparation ended when the in-memory host received the data, before any disk write. The long reply figure adds up screen updates for 72 streamed chunks.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="images/veridis/time-en-dark.svg">
    <img src="images/veridis/time-en.svg" width="560" alt="SillyTavern 1.20.1 vs VeridisTavern 1.0.2. Text after selection 14.10 → 0.96 s. Latest panel 14.75 → 1.61 s. Text including page setup 17.04 → 5.19 s.">
  </picture>
</p>

## Full web interface in 1.0.4

Each WebKit run used a fresh session, the same large card, the same extensions and replayed external resources. The clock started on navigation to the full web interface. This pair completed the same panel interaction.

| Startup modules | Page requests | First text | Opening buttons visible |
| --- | ---: | ---: | ---: |
| Individual files | 760 | 8.84 s | 11.63 s |
| Combined transfer | 353 | 7.44 s | 10.07 s |

Counts cover resources recorded by the main document. The 7.44 seconds here measures time to first text on the web, independently of the everyday app startup test.
