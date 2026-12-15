# Flat inline-SVG versions of the emoji the figures use (36x36 viewBox).
def face(inner):
    return ('<circle cx="18" cy="18" r="16.2" fill="#FFD23F" stroke="#E0A100" stroke-width="1.6"/>' + inner)

EYE_L = '<circle cx="12.2" cy="15.6" r="2.2" fill="#3B2B1A"/>'
EYE_R = '<circle cx="23.8" cy="15.6" r="2.2" fill="#3B2B1A"/>'
SMILE = '<path d="M11.3 22.6 Q18 28.4 24.7 22.6" fill="none" stroke="#3B2B1A" stroke-width="2.3" stroke-linecap="round"/>'

HEART = ('<path d="M18 31 C8 23.5 4 18.6 4 13.6 C4 9.3 7.3 6.5 11 6.5 C13.7 6.5 16.4 8 18 10.6 '
         'C19.6 8 22.3 6.5 25 6.5 C28.7 6.5 32 9.3 32 13.6 C32 18.6 28 23.5 18 31 Z" ')

def gear():
    teeth = ''.join(
        f'<rect x="16.5" y="2.3" width="3" height="6.4" rx="1" transform="rotate({a} 18 18)" fill="#7B8794"/>'
        for a in range(0, 360, 45))
    return (f'<g>{teeth}<circle cx="18" cy="18" r="9.6" fill="#7B8794"/>'
            '<circle cx="18" cy="18" r="4" fill="#FFFFFF"/></g>')

def blossom():
    petals = ''.join(
        f'<ellipse cx="18" cy="9.4" rx="3.4" ry="5.6" fill="#FFFFFF" stroke="#E3D5B0" stroke-width="0.9" transform="rotate({a} 18 18)"/>'
        for a in range(0, 360, 45))
    return f'<g>{petals}<circle cx="18" cy="18" r="4.6" fill="#FFC93C" stroke="#E0A100" stroke-width="0.9"/></g>'

EMOJI = {
    '\U0001F60E': face(
        '<path d="M4.8 15 H31.2" stroke="#1C1C1C" stroke-width="2.6"/>'
        '<path d="M6.2 12.2 H17.4 V15.6 C17.4 18.4 15.2 19.8 12 19.8 C8.8 19.8 6.2 18 6.2 15.2 Z" fill="#1C1C1C"/>'
        '<path d="M18.6 12.2 H29.8 V15.2 C29.8 18 27.2 19.8 24 19.8 C20.8 19.8 18.6 18.4 18.6 15.6 Z" fill="#1C1C1C"/>'
        '<path d="M17.4 13.6 H18.6" stroke="#1C1C1C" stroke-width="1.8"/>'
        '<path d="M12.3 24.2 Q18 28 23.7 24.2" fill="none" stroke="#3B2B1A" stroke-width="2.4" stroke-linecap="round"/>'),
    '\U0001F609': face(
        EYE_L +
        '<path d="M20.6 16 Q23.6 13 26.8 16" fill="none" stroke="#3B2B1A" stroke-width="2.6" stroke-linecap="round"/>' +
        '<path d="M10.8 22 Q18 29 25.2 22" fill="none" stroke="#3B2B1A" stroke-width="2.4" stroke-linecap="round"/>'),
    '\U0001F60D': face(
        '<path d="M12 20.6 C9.4 17.8 6.4 15.6 7.8 12.9 C8.8 11 11.4 11.4 12 13.2 C12.6 11.4 15.2 11 16.2 12.9 C17.6 15.6 14.6 17.8 12 20.6 Z" fill="#E63950"/>'
        '<path d="M24 20.6 C21.4 17.8 18.4 15.6 19.8 12.9 C20.8 11 23.4 11.4 24 13.2 C24.6 11.4 27.2 11 28.2 12.9 C29.6 15.6 26.6 17.8 24 20.6 Z" fill="#E63950"/>'
        '<path d="M11.4 23.4 Q18 31.4 24.6 23.4 Z" fill="#3B2B1A"/>'),
    '\U0001F60C': face(
        '<path d="M9.4 15.4 Q12 18 14.6 15.4 M21.4 15.4 Q24 18 26.6 15.4" fill="none" stroke="#3B2B1A" stroke-width="2.3" stroke-linecap="round"/>' +
        '<path d="M12.4 23 Q18 27.6 23.6 23" fill="none" stroke="#3B2B1A" stroke-width="2.3" stroke-linecap="round"/>'),
    '\U0001F60F': face(
        '<path d="M9.4 15.4 H15.2 M20.8 15.4 H26.6" stroke="#3B2B1A" stroke-width="2.6" stroke-linecap="round"/>'
        '<path d="M12.4 23.4 Q18.6 27 22.6 23.6 Q25 22.4 26.2 20.6" fill="none" stroke="#3B2B1A" stroke-width="2.4" stroke-linecap="round"/>'),
    '\U0001F605': face(
        '<path d="M9.6 14.8 Q12 12.4 14.4 14.8 M21.6 14.8 Q24 12.4 26.4 14.8" fill="none" stroke="#3B2B1A" stroke-width="2.3" stroke-linecap="round"/>'
        '<path d="M11 22.6 Q18 31.4 25 22.6 Z" fill="#3B2B1A"/>'
        '<path d="M29 6.4 C31 9.6 32.2 11.4 32.2 13 C32.2 15 30.7 16.2 29 16.2 C27.3 16.2 25.8 15 25.8 13 C25.8 11.4 27 9.6 29 6.4 Z" fill="#4FA8E8" stroke="#2E86C8" stroke-width="0.9"/>'),
    '\U0001F636': face(EYE_L + EYE_R),
    '\U0001F642': face(EYE_L + EYE_R + SMILE),
    '\U0001F923': ('<g transform="rotate(-10 18 18)">' + face(
        '<path d="M7.8 13.4 L12.4 16 L7.8 18.6 M28.2 13.4 L23.6 16 L28.2 18.6" fill="none" stroke="#3B2B1A" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/>'
        '<path d="M9.6 20.6 Q18 33.6 26.4 20.6 Z" fill="#3B2B1A"/>'
        '<path d="M4.2 13 C2.6 14 2.4 16.4 3.6 17.8 C4.6 19 5.2 18.6 4.8 16.6 Z" fill="#4FA8E8"/>'
        '<path d="M31.8 13 C33.4 14 33.6 16.4 32.4 17.8 C31.4 19 30.8 18.6 31.2 16.6 Z" fill="#4FA8E8"/>') + '</g>'),
    '\U0001F916': (
        '<line x1="18" y1="9" x2="18" y2="5" stroke="#3E5162" stroke-width="2.2" stroke-linecap="round"/>'
        '<circle cx="18" cy="4.2" r="2.2" fill="#F26B38"/>'
        '<rect x="6.4" y="9.4" width="23.2" height="19.6" rx="6" fill="#5A6E80" stroke="#3E5162" stroke-width="1.5"/>'
        '<rect x="2.6" y="15" width="3.8" height="8" rx="1.8" fill="#3E5162"/>'
        '<rect x="29.6" y="15" width="3.8" height="8" rx="1.8" fill="#3E5162"/>'
        '<circle cx="12.8" cy="17.4" r="3.4" fill="#FFFFFF"/>'
        '<circle cx="23.2" cy="17.4" r="3.4" fill="#FFFFFF"/>'
        '<circle cx="12.8" cy="17.8" r="1.6" fill="#2C3E50"/>'
        '<circle cx="23.2" cy="17.8" r="1.6" fill="#2C3E50"/>'
        '<path d="M13.2 24.2 H22.8" stroke="#C9D6E0" stroke-width="2.4" stroke-linecap="round"/>'),
    '\U0001F440': (
        '<ellipse cx="9.5" cy="18" rx="7.6" ry="8.8" fill="#FFFFFF" stroke="#C9A66B" stroke-width="1.5"/>'
        '<ellipse cx="26.5" cy="18" rx="7.6" ry="8.8" fill="#FFFFFF" stroke="#C9A66B" stroke-width="1.5"/>'
        '<circle cx="11" cy="18.6" r="4.3" fill="#7A4B2A"/>'
        '<circle cx="11" cy="18.6" r="2" fill="#241610"/>'
        '<circle cx="12.4" cy="16.8" r="1" fill="#FFFFFF"/>'
        '<circle cx="25" cy="18.6" r="4.3" fill="#7A4B2A"/>'
        '<circle cx="25" cy="18.6" r="2" fill="#241610"/>'
        '<circle cx="26.4" cy="16.8" r="1" fill="#FFFFFF"/>'),
    '\U0001F47B': (
        '<path d="M18 4 C10.4 4 6.4 9.6 6.4 16.6 V31 L10 28 L13.2 31 L16.2 28 L19.2 31 L22.2 28 L25.2 31 L28.4 28 L31.6 31 V16.6 C31.6 9.6 25.6 4 18 4 Z" fill="#FFFFFF" stroke="#B8C4CE" stroke-width="1.7" stroke-linejoin="round"/>'
        '<ellipse cx="13.2" cy="16" rx="2" ry="2.9" fill="#2C3E50"/>'
        '<ellipse cx="22.8" cy="16" rx="2" ry="2.9" fill="#2C3E50"/>'
        '<ellipse cx="18" cy="22.4" rx="2.5" ry="3.5" fill="#2C3E50"/>'),
    '\U0001F496': (
        HEART + 'fill="#F45B9B" stroke="#D93A7E" stroke-width="1.4"/>'
        '<path d="M29 3.6 l1 2.5 2.5 1 -2.5 1 -1 2.5 -1 -2.5 -2.5 -1 2.5 -1 z" fill="#FFD23F"/>'
        '<path d="M7 6 l0.7 1.7 1.7 0.7 -1.7 0.7 -0.7 1.7 -0.7 -1.7 -1.7 -0.7 1.7 -0.7 z" fill="#FFE066"/>'),
    '\u2764': HEART + 'fill="#E63950" stroke="#C2283E" stroke-width="1.2"/>',
    '\u2728': (
        '<path d="M23 7 C23.8 12.4 25.8 14.4 31 15.4 C25.8 16.4 23.8 18.4 23 23.8 C22.2 18.4 20.2 16.4 15 15.4 C20.2 14.4 22.2 12.4 23 7 Z" fill="#FFD23F" stroke="#F0B429" stroke-width="1"/>'
        '<path d="M10.5 15.6 C11 18.8 12.2 20 15.4 20.6 C12.2 21.2 11 22.4 10.5 25.6 C10 22.4 8.8 21.2 5.6 20.6 C8.8 20 10 18.8 10.5 15.6 Z" fill="#FFE066" stroke="#F0B429" stroke-width="0.9"/>'
        '<path d="M13.6 5 C13.9 7.2 14.6 7.9 16.6 8.3 C14.6 8.7 13.9 9.4 13.6 11.6 C13.3 9.4 12.6 8.7 10.6 8.3 C12.6 7.9 13.3 7.2 13.6 5 Z" fill="#FFD23F"/>'),
    '\u26A1': '<path d="M20.8 3 L8 20.4 H16.2 L13.8 33 L28 14.8 H19.4 Z" fill="#FFCE31" stroke="#E0A800" stroke-width="1.3" stroke-linejoin="round"/>',
    '\u2699': gear(),
    '\U0001F511': (
        '<g transform="rotate(-42 18 18)">'
        '<circle cx="18" cy="9.2" r="5.8" fill="none" stroke="#E2AE22" stroke-width="3.4"/>'
        '<path d="M18 15 V31" stroke="#E2AE22" stroke-width="3.6" stroke-linecap="round"/>'
        '<path d="M18 25.4 H23.4 M18 29.6 H21.6" stroke="#E2AE22" stroke-width="3.4" stroke-linecap="round"/>'
        '</g>'),
    '\U0001F4A1': (
        '<circle cx="18" cy="13.6" r="9.6" fill="#FFD23F" stroke="#E0A800" stroke-width="1.6"/>'
        '<path d="M14 12.4 Q15.6 9.2 18.8 8.6" fill="none" stroke="#FFF3B0" stroke-width="1.9" stroke-linecap="round"/>'
        '<path d="M13.4 23.8 H22.6 M14 27.4 H22 M15.2 30.8 H20.8" stroke="#7B8794" stroke-width="2.7" stroke-linecap="round"/>'),
    '\U0001F3A8': (
        '<path d="M18 4 C9.6 4 3.4 10 3.4 17.4 C3.4 24.4 9 27.6 13 29.4 C15.6 30.6 15.4 32.6 18 32.6 C25.8 32.6 32.6 26 32.6 17.4 C32.6 10 26.4 4 18 4 Z" fill="#EAC79C" stroke="#B89463" stroke-width="1.5"/>'
        '<circle cx="10.6" cy="13" r="2.9" fill="#E85A4F"/>'
        '<circle cx="17.6" cy="9" r="2.9" fill="#F6C445"/>'
        '<circle cx="24.6" cy="11" r="2.9" fill="#5BA9E0"/>'
        '<circle cx="27.4" cy="18.6" r="2.9" fill="#5FBF7A"/>'
        '<circle cx="10.4" cy="21" r="2.9" fill="#F08A3C"/>'
        '<circle cx="20.6" cy="22.4" r="3.5" fill="#FFF8F0" stroke="#B89463" stroke-width="1.3"/>'),
    '\U0001F6E0': (
        '<path d="M7.6 28.4 L20 16" stroke="#9AA6B2" stroke-width="4.6" stroke-linecap="round"/>'
        '<path d="M21.4 14.6 A5.2 5.2 0 1 0 15 8.2 L18.6 11.8" fill="none" stroke="#9AA6B2" stroke-width="4.6" stroke-linecap="round"/>'
        '<path d="M8.8 9.2 L27 27.4" stroke="#B5814E" stroke-width="3.4" stroke-linecap="round"/>'
        '<path d="M22.6 22.4 L29.4 15.6" stroke="#7B8794" stroke-width="5.4" stroke-linecap="round"/>'
        '<path d="M5.4 24.6 L10 20" stroke="#7B8794" stroke-width="5.4" stroke-linecap="round"/>'),
    '\U0001F9F0': (
        '<path d="M12 14.4 C12 9.8 13.6 8.2 18 8.2 C22.4 8.2 24 9.8 24 14.4" fill="none" stroke="#6B7C8A" stroke-width="2.8" stroke-linecap="round"/>'
        '<rect x="4" y="14" width="28" height="17" rx="3" fill="#C9483B" stroke="#9E352A" stroke-width="1.5"/>'
        '<path d="M4 20.2 H32" stroke="#9E352A" stroke-width="1.3"/>'
        '<rect x="15.2" y="12.4" width="5.6" height="4" rx="1" fill="#F0C419" stroke="#B89410" stroke-width="0.8"/>'),
    '\U0001F4E6': (
        '<path d="M5 11 L10.8 6.4 H25.2 L31 11 Z" fill="#E4BA82" stroke="#B3834A" stroke-width="1.4" stroke-linejoin="round"/>'
        '<rect x="5" y="11" width="26" height="20.6" rx="1.6" fill="#D9A96C" stroke="#B3834A" stroke-width="1.5"/>'
        '<rect x="14.8" y="11" width="6.4" height="20.6" fill="#F1DDBB" opacity="0.92"/>'
        '<path d="M5 17.2 H31" stroke="#B3834A" stroke-width="1.1"/>'),
    '\U0001F5B1': (
        '<path d="M18 8.8 V4.4" stroke="#9AA6B2" stroke-width="1.9" stroke-linecap="round"/>'
        '<rect x="9.6" y="8.8" width="16.8" height="24" rx="8.4" fill="#E6EAEE" stroke="#9AA6B2" stroke-width="1.9"/>'
        '<path d="M9.8 17 H26.2" stroke="#9AA6B2" stroke-width="1.5"/>'
        '<rect x="16.2" y="11.6" width="3.6" height="6.6" rx="1.8" fill="#7B8794"/>'),
    '\U0001F44E': (
        '<path d="M13 8 H27.2 V19 H22.4 L20.3 30.3 C20 31.5 18.9 32.1 17.8 31.7 C16.9 31.3 16.5 30.2 16.7 29.2 L17.9 19 H10.4 C8.2 19 6.8 17.3 7.2 15.2 L8.2 9.4 C8.4 8.5 9.2 8 10.1 8 Z" fill="#FFD23F" stroke="#E0A100" stroke-width="1.6" stroke-linejoin="round"/>'
        '<path d="M13 8 V19" stroke="#E0A100" stroke-width="1.4"/>'),
    '\U0001F464': (
        '<circle cx="18" cy="12.4" r="6.6" fill="#5B6E80"/>'
        '<path d="M5.4 32.4 C5.4 23.6 10.4 20.6 18 20.6 C25.6 20.6 30.6 23.6 30.6 32.4 Z" fill="#5B6E80"/>'),
    '\U0001F33C': blossom(),
    '\U0001F64C': (
        '<rect x="6.6" y="10.4" width="7" height="18.6" rx="3.5" fill="#FFD23F" stroke="#E0A100" stroke-width="1.3" transform="rotate(-20 10 19)"/>'
        '<rect x="22.4" y="10.4" width="7" height="18.6" rx="3.5" fill="#FFD23F" stroke="#E0A100" stroke-width="1.3" transform="rotate(20 26 19)"/>'
        '<path d="M4.6 10.4 L2 7.8 M8.4 8.2 L7 4.8 M31.4 10.4 L34 7.8 M27.6 8.2 L29 4.8" stroke="#E0A100" stroke-width="1.9" stroke-linecap="round"/>'
        '<path d="M2.6 14.4 L5 13.6 M33.4 14.4 L31 13.6" stroke="#E0A100" stroke-width="1.9" stroke-linecap="round"/>'),
}

def outer(content, cls='em'):
    return f'<svg class="{cls}" viewBox="0 0 36 36" xmlns="http://www.w3.org/2000/svg" aria-hidden="true">{content}</svg>'
